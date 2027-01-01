use std::path::PathBuf;
mod identity;

fn main() {
    println!("cargo:rerun-if-changed=identity.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let logo = identity::emblem(true);
    let mark = identity::emblem(false);
    identity::scaled(&logo, 256).save(out.join("deep-dive.png")).unwrap();
    let mark = identity::scaled(&mark, 256);
    std::fs::write(out.join("logo.rgba"), mark.as_raw()).unwrap();
    mark.save(out.join("mark.png")).unwrap();
    identity::horizon(&mark).save_png(out.join("horizon.png")).unwrap();
    #[cfg(windows)]
    windows_resources(&logo, &out);
}

#[cfg(windows)]
fn windows_resources(logo: &image::RgbaImage, out: &std::path::Path) {
    let ico = out.join("buadive.ico");
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    let frames: Vec<_> = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256].into_iter()
        .map(|n| IcoFrame::as_png(identity::scaled(logo, n).as_raw(), n, n,
                                   image::ExtendedColorType::Rgba8).unwrap()).collect();
    IcoEncoder::new(std::fs::File::create(&ico).unwrap()).encode_images(&frames).unwrap();
    winresource::WindowsResource::new()
        .set_icon(ico.to_str().unwrap())
        .set("ProductName", "Deep Dive")
        .set("FileDescription", "Deep Dive")
        .compile().unwrap();
}
