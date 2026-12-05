//! The pictures the extensions bring.
//!
//! An extension may bring an icon of its own: a **PNG** or an **SVG** in
//! the folder of the extension. The editor draws it in the place where the
//! glyph of the icon font would be, so that a person can tell whose view
//! they are looking at.
//!
//! The two kinds are not the same:
//!
//! * A **PNG** is a picture with colours of its own. The editor draws it as
//!   it is.
//! * An **SVG** is a **mask**: it says a shape, and the editor gives it the
//!   colour of the bar it is drawn on. A black icon that is invisible in a
//!   dark theme is not an icon.

use std::path::Path;

/// One picture, in the pixels the GPU wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The width of the picture, in pixels.
    pub width: u32,
    /// The height of the picture, in pixels.
    pub height: u32,
    /// The pixels: four bytes each, red, green, blue and alpha.
    pub rgba: Vec<u8>,
    /// Whether the picture is a **mask**.
    ///
    /// The colours of a mask do not matter, only its shape does: the editor
    /// gives it the colour of the bar it is drawn on.
    pub mask: bool,
}

impl Picture {
    /// The picture in the colour of the bar it is drawn on.
    ///
    /// A picture that is not a mask keeps the colours it came with.
    pub fn in_the_colour_of(&self, red: u8, green: u8, blue: u8) -> Vec<u8> {
        if !self.mask {
            return self.rgba.clone();
        }
        let mut rgba = self.rgba.clone();
        for pixel in rgba.chunks_exact_mut(4) {
            pixel[0] = red;
            pixel[1] = green;
            pixel[2] = blue;
        }
        rgba
    }
}

/// Reads a picture of an extension and makes it the size the bar wants.
///
/// The name of the file says what it is: a `.png` is a picture and a `.svg`
/// is a mask. A picture that cannot be read is **said out loud**: an
/// extension with a broken icon still is an extension, and the icon of the
/// extensions is drawn in its place.
pub fn read_a_picture(path: &Path, size: u32) -> Result<Picture, String> {
    let size = size.max(1);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.ends_with(".svg") {
        read_an_svg(path, size)
    } else {
        read_a_png(path, size)
    }
}

/// Reads a PNG and makes it the size the bar wants.
fn read_a_png(path: &Path, size: u32) -> Result<Picture, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|error| format!("图标 {} 打不开：{error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("图标 {} 的格式认不出来：{error}", path.display()))?;
    let picture = reader
        .decode()
        .map_err(|error| format!("图标 {} 读不出来：{error}", path.display()))?;
    let picture = picture.resize_exact(size, size, image::imageops::FilterType::Triangle);
    Ok(Picture {
        width: size,
        height: size,
        rgba: picture.to_rgba8().into_raw(),
        mask: false,
    })
}

/// Reads an SVG and draws it at the size the bar wants.
fn read_an_svg(path: &Path, size: u32) -> Result<Picture, String> {
    let data = std::fs::read(path)
        .map_err(|error| format!("图标 {} 读不出来：{error}", path.display()))?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
        .map_err(|error| format!("图标 {} 不是能画的 SVG：{error}", path.display()))?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| format!("图标 {} 画不出来：画布建不起来", path.display()))?;
    let drawn = tree.size();
    let longest = drawn.width().max(drawn.height()).max(1.0);
    let scale = size as f32 / longest;
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // The pixels of the canvas are **premultiplied**: the colour of a pixel
    // that is half covered is half the colour it really has. The shader of
    // the pictures wants the colours as they are, so they are divided back.
    let mut rgba = Vec::with_capacity(size as usize * size as usize * 4);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgba.push(color.red());
        rgba.push(color.green());
        rgba.push(color.blue());
        rgba.push(color.alpha());
    }
    Ok(Picture {
        width: size,
        height: size,
        rgba,
        mask: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_scratch(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join("codeweaver-extension-icons");
        std::fs::create_dir_all(&folder).expect("the folder is there");
        folder.join(name)
    }

    #[test]
    fn a_png_is_read_and_made_the_size_the_bar_wants() {
        let path = a_scratch("one.png");
        let picture = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        picture.save(&path).expect("the picture is written");
        let read = read_a_picture(&path, 16).expect("the picture is read");
        assert_eq!(read.width, 16);
        assert_eq!(read.height, 16);
        assert_eq!(read.rgba.len(), 16 * 16 * 4);
        assert!(!read.mask, "a png keeps its own colours");
        assert_eq!(read.rgba[0], 10);
        assert_eq!(read.rgba[3], 255);
    }

    #[test]
    fn an_svg_is_drawn_as_a_mask() {
        let path = a_scratch("one.svg");
        std::fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#000000"/></svg>"##,
        )
        .expect("the file is written");
        let read = read_a_picture(&path, 20).expect("the picture is drawn");
        assert_eq!(read.width, 20);
        assert!(read.mask, "an svg is a mask");
        // The shape is there: the alpha of the middle is not zero.
        let middle = ((10 * 20) + 10) * 4;
        assert_eq!(read.rgba[middle + 3], 255, "the middle is covered");
        // The mask takes the colour of the bar it is drawn on.
        let colored = read.in_the_colour_of(1, 2, 3);
        assert_eq!(&colored[0..3], &[1, 2, 3]);
        assert_eq!(colored[3], 255);
    }

    #[test]
    fn a_picture_that_is_not_there_says_so() {
        let said = read_a_picture(Path::new("C:/this-picture-is-not-there-at-all.png"), 16)
            .expect_err("there is no picture");
        assert!(said.contains("打不开"), "got {said}");
    }
}
