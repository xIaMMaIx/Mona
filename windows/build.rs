//! Compile the shaders ahead of time, so that the app starts instantly and
//! needs no compiler DLL at run time.
use std::{env, fs, path::Path, thread};
use windows::Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob, ID3DInclude, D3D_SHADER_MACRO};
use windows::core::{PCSTR, s};

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

fn compile(source: &[u8], entry: PCSTR, pose: bool, out: &Path) {
    let on = [D3D_SHADER_MACRO { Name: s!("POSE"), Definition: s!("1") }, D3D_SHADER_MACRO::default()];
    let (mut code, mut log) = (None, None);
    let result = unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), s!("cat.hlsl"), pose.then_some(on.as_ptr()),
                   None::<&ID3DInclude>, entry, s!("cs_5_0"), D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut log))
    };
    if let Err(e) = result {
        panic!("{e}\n{}", log.map(|l| String::from_utf8_lossy(bytes(&l)).into_owned()).unwrap_or_default());
    }
    fs::write(out, bytes(&code.unwrap())).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shaders/cat.hlsl");
    println!("cargo:rerun-if-changed=assets/mona.ico");
    let source = fs::read("shaders/cat.hlsl").unwrap();
    let dir = env::var("OUT_DIR").unwrap();
    let dir = Path::new(&dir);
    thread::scope(|t| {
        t.spawn(|| compile(&source, s!("poseRig"), true, &dir.join("pose.cso")));
        t.spawn(|| compile(&source, s!("kitten"), false, &dir.join("kitten.cso")));
    });
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/mona.ico", "1")
        .set("ProductName", "Mona")
        .set("FileDescription", "Mona")
        .compile()
        .unwrap();
}
