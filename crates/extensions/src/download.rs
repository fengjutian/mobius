use std::io::Write;
use std::path::Path;
use std::time::Duration;

use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, RedirectPolicy, Request, Url};

use crate::{Installed, install_from_zip};

const MAX_PACKAGE_BYTES: usize = 64 * 1024 * 1024;

/// Downloads a ZIP package before passing it to the regular extension installer.
pub fn install_from_url(
    url: &str,
    folder: &Path,
    known: &[Installed],
) -> Result<Installed, String> {
    let package = download_to_a_file(url, folder)?;
    install_from_zip(&package, folder, known)
}

/// Downloads a package into a file of its own.
///
/// The file is **temporary**: it is gone when the value is dropped, so a
/// package that was downloaded for an upgrade does not stay behind on the
/// disk of the person.
pub(crate) fn download_to_a_file(url: &str, folder: &Path) -> Result<tempfile::TempPath, String> {
    let url = Url::parse(url).map_err(|error| format!("无效的扩展下载地址：{error}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("扩展下载地址必须是 HTTP 或 HTTPS URL".into());
    }
    let request = Request::get(url.as_str())
        .follow_redirects(RedirectPolicy::FollowLimit(5))
        .timeout(Duration::from_secs(60))
        .body(AsyncBody::default())
        .map_err(|error| format!("无法创建扩展下载请求：{error}"))?;
    let client = reqwest_client::ReqwestClient::proxy_and_user_agent(None, "CodeWeaver")
        .map_err(|_| "无法初始化扩展下载客户端".to_owned())?;
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("无法创建扩展下载目录：{error}"))?;
    let mut package = tempfile::NamedTempFile::new_in(folder)
        .map_err(|error| format!("无法创建扩展临时文件：{error}"))?;

    futures::executor::block_on(async {
        let mut response = client.send(request).await.map_err(|_| "扩展下载失败")?;
        if !response.status().is_success() {
            return Err(format!("扩展下载失败，HTTP {}", response.status()));
        }
        let mut total = 0;
        let mut buffer = [0; 16 * 1024];
        loop {
            let read = response
                .body_mut()
                .read(&mut buffer)
                .await
                .map_err(|error| format!("无法读取扩展下载内容：{error}"))?;
            if read == 0 {
                break;
            }
            total += read;
            if total > MAX_PACKAGE_BYTES {
                return Err("扩展下载超过 64 MiB".into());
            }
            package
                .write_all(&buffer[..read])
                .map_err(|error| format!("无法写入扩展临时文件：{error}"))?;
        }
        Ok(())
    })?;
    Ok(package.into_temp_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Cursor};
    use std::net::TcpListener;

    #[test]
    fn downloads_and_installs_a_zip() {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file("extension.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive
            .write_all(
                br#"{"name":"remote-tool","version":"1.0.0","engines":{"codeweaver":">=0.10.0"}}"#,
            )
            .unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            stream.write_all(&bytes).unwrap();
        });
        let folder = crate::testing::scratch_dir("download-and-install");
        let installed = install_from_url(
            &format!("http://{address}/extension.zip"),
            &folder,
            &[],
        )
        .unwrap();
        assert_eq!(installed.manifest.id(), "remote-tool");
        assert!(installed.folder.join("extension.json").is_file());
        server.join().unwrap();
    }
}
