use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/modklin.ico");
    println!("cargo:rerun-if-changed=assets/modklin.manifest");
    if env::var("CARGO_CFG_WINDOWS").is_err()
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    // A native .res holds one icon resource per frame and one group pointing to them.
    // Writing it directly keeps the build independent of the Windows resource compiler.
    let ico = include_bytes!("assets/modklin.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    let mut resource = Vec::new();
    record(&mut resource, 0, 0, &[]);
    for (index, entry) in ico[6..6 + usize::from(count) * 16]
        .chunks_exact(16)
        .enumerate()
    {
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        let id = (index + 1) as u16;
        record(&mut resource, 3, id, &ico[offset..offset + size]);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    record(&mut resource, 14, 1, &group);
    // RT_MANIFEST, CREATEPROCESS_MANIFEST_RESOURCE_ID
    record(
        &mut resource,
        24,
        1,
        include_bytes!("assets/modklin.manifest"),
    );
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("modklin.res");
    fs::write(&path, resource).expect("write Modklin icon resource");
    println!("cargo:rustc-link-arg-bin=modklin={}", path.display());
}

fn record(output: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_le_bytes());
    output.extend_from_slice(&32_u32.to_le_bytes());
    for value in [0xffff, kind, 0xffff, name] {
        output.extend_from_slice(&value.to_le_bytes());
    }
    output.extend_from_slice(&[0; 16]);
    output.extend_from_slice(data);
    output.resize(output.len().next_multiple_of(4), 0);
}
