//! The window as a picture.
//!
//! The frame of the window is drawn into a texture of the device — the
//! **second target** of [ADR-0012] — the pixels are read back, and the
//! picture is written as a PNG.
//!
//! Why the second target and not the surface: the surface of the window is
//! shown by the screen, and what is on it belongs to the person looking at
//! it. A picture that is wanted by somebody else — a picture in a report, a
//! picture of a bug — is drawn into a texture of its own, on the same
//! device, with the same pipelines and the same atlas of the glyphs.
//!
//! [ADR-0012]: ../../../docs/adr/0012-gpu-resource-model.md

use std::path::Path;

use mobius_render::{FrameScene, Renderer};

/// Draws the scene into a texture and writes it as a PNG.
///
/// The path is the file the picture is written to; the folders of it are
/// made if they are not there.
pub fn save(
    renderer: &mut Renderer,
    scene: &FrameScene,
    scale: f64,
    path: &Path,
) -> Result<(), String> {
    renderer
        .render_to_texture(scene, scale)
        .map_err(|error| format!("窗口画不进离屏的纹理：{error}"))?;
    let (width, height, pixels) = read_the_pixels(renderer)?;
    let picture = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "读回来的像素凑不齐一张图".to_owned())?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("文件夹 {} 建不出来：{error}", folder.display()))?;
    }
    picture
        .save(path)
        .map_err(|error| format!("图写不进 {}：{error}", path.display()))?;
    Ok(())
}

/// Reads the pixels of the offscreen target back into memory.
///
/// The rows of a texture are padded to a multiple of 256 bytes, and the
/// first row is at the top: both are undone here, so that the picture is
/// the way the person saw it.
fn read_the_pixels(renderer: &Renderer) -> Result<(u32, u32, Vec<u8>), String> {
    let Some(target) = renderer.offscreen_target() else {
        return Err("窗口没有画进离屏的纹理".to_owned());
    };
    let size = target.size();
    let width = size.width;
    let height = size.height;
    if width == 0 || height == 0 {
        return Err("窗口还没有大小".to_owned());
    }
    let bytes_per_row = width as usize * 4;
    let padded = bytes_per_row.div_ceil(256) * 256;
    let buffer = renderer.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("codeweaver-picture-readback"),
        size: (padded * height as usize) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = renderer
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("codeweaver-picture-encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target.texture(),
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    renderer.queue().submit([encoder.finish()]);

    // The reading waits for the GPU: a picture that is half written is not a
    // picture.
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    renderer
        .device()
        .poll(wgpu::PollType::Wait)
        .map_err(|error| format!("等显卡把画面交出来时出错了：{error}"))?;
    receiver
        .recv()
        .map_err(|_| "等显卡把画面交出来时出错了".to_owned())?
        .map_err(|error| format!("画面的像素读不回来：{error}"))?;

    let data = slice.get_mapped_range();
    let mut pixels = vec![0u8; bytes_per_row * height as usize];
    for row in 0..height as usize {
        let from = row * padded;
        let to = row * bytes_per_row;
        pixels[to..to + bytes_per_row].copy_from_slice(&data[from..from + bytes_per_row]);
    }
    drop(data);
    buffer.unmap();

    // The first row of a texture is at the top, and the first row of a
    // picture is at the bottom: the picture is turned the right way up.
    let mut upright = vec![0u8; pixels.len()];
    for row in 0..height as usize {
        let from = row * bytes_per_row;
        let to = (height as usize - 1 - row) * bytes_per_row;
        upright[to..to + bytes_per_row].copy_from_slice(&pixels[from..from + bytes_per_row]);
    }
    Ok((width, height, upright))
}

/// The folder the pictures of the editor are written to.
///
/// It is the folder of the data of the editor: the pictures are not part of
/// a project, and a project must not be filled with them.
pub fn the_folder_of_the_pictures() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)?;
    Some(base.join("CodeWeaver").join("shots"))
}

/// The path of the next picture.
///
/// The name is the name of the workspace and a number, so that the pictures
/// of one project are together and do not hide each other.
pub fn the_path_of_the_next_picture(name: &str) -> Option<std::path::PathBuf> {
    let folder = the_folder_of_the_pictures()?;
    let name = if name.trim().is_empty() {
        "window".to_owned()
    } else {
        name.trim().to_owned()
    };
    let mut number = 1;
    loop {
        let path = folder.join(format!("{name}-{number}.png"));
        if !path.exists() {
            return Some(path);
        }
        number += 1;
        if number > 999 {
            return Some(folder.join(format!("{name}.png")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_named_after_the_project_and_a_number() {
        let path = the_path_of_the_next_picture("editor").expect("the folder is there");
        let name = path
            .file_name()
            .expect("the file has a name")
            .to_string_lossy();
        assert!(name.starts_with("editor-"), "got {name}");
        assert!(name.ends_with(".png"), "got {name}");
    }

    #[test]
    fn a_project_without_a_name_gets_the_name_of_the_window() {
        let path = the_path_of_the_next_picture("  ").expect("the folder is there");
        let name = path
            .file_name()
            .expect("the file has a name")
            .to_string_lossy();
        assert!(name.starts_with("window-"), "got {name}");
    }
}
