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
    let [major, minor, patch] = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|s| {
        s.parse::<u16>()
            .expect("Windows version component exceeds 65535")
    });
    let file_version = format!("{major}.{minor}.{patch}.0");
    for (lang, description) in [
        (0x0419, "Modklin — редактор сборок Minecraft Java"),
        (0x0409, "Modklin — Minecraft Java Modpack Editor"),
    ] {
        let info = version_info(lang, description, &file_version, [major, minor, patch]);
        localized_record(&mut resource, 16, 1, lang, &info);
    }
    // RT_MANIFEST, CREATEPROCESS_MANIFEST_RESOURCE_ID
    record(
        &mut resource,
        24,
        1,
        include_str!("assets/modklin.manifest")
            .replace("@VERSION@", &file_version)
            .as_bytes(),
    );
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("modklin.res");
    fs::write(&path, resource).expect("write Modklin icon resource");
    println!("cargo:rustc-link-arg-bin=modklin={}", path.display());
}

fn record(output: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    localized_record(output, kind, name, 0, data);
}

fn localized_record(output: &mut Vec<u8>, kind: u16, name: u16, lang: u16, data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_le_bytes());
    output.extend_from_slice(&32_u32.to_le_bytes());
    for value in [0xffff, kind, 0xffff, name] {
        output.extend_from_slice(&value.to_le_bytes());
    }
    output.extend_from_slice(&[0; 6]);
    output.extend_from_slice(&lang.to_le_bytes());
    output.extend_from_slice(&[0; 8]);
    output.extend_from_slice(data);
    output.resize(output.len().next_multiple_of(4), 0);
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

// VS_VERSIONINFO children start on DWORD boundaries. Value lengths are
// measured in UTF-16 code units for strings and bytes for binary values.
fn block(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0, 0];
    let units = if text { value.len() / 2 } else { value.len() };
    bytes.extend_from_slice(&u16::try_from(units).unwrap().to_le_bytes());
    bytes.extend_from_slice(&u16::from(text).to_le_bytes());
    bytes.extend(wide(key));
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend_from_slice(value);
    for child in children {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend_from_slice(child);
    }
    let length = u16::try_from(bytes.len()).unwrap();
    bytes[..2].copy_from_slice(&length.to_le_bytes());
    bytes
}

fn version_info(
    lang: u16,
    description: &str,
    file_version: &str,
    [major, minor, patch]: [u16; 3],
) -> Vec<u8> {
    let high = (u32::from(major) << 16) | u32::from(minor);
    let low = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xFEEF04BD, 0x00010000, high, low, high, low, 0x3f, 0, 0x00040004, 1, 0, 0,
        0, // VOS_NT_WINDOWS32, VFT_APP
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let strings = [
        ("CompanyName", "Cashoffi"),
        ("FileDescription", description),
        ("FileVersion", file_version),
        ("InternalName", "Modklin"),
        ("LegalCopyright", "© 2026 Cashoffi"),
        ("OriginalFilename", "Modklin.exe"),
        ("ProductName", "Modklin"),
        ("ProductVersion", env!("CARGO_PKG_VERSION")),
    ]
    .map(|(key, value)| block(key, true, &wide(value), &[]));
    let table = block(&format!("{lang:04X}04B0"), true, &[], &strings);
    let translation = [lang.to_le_bytes(), 1200u16.to_le_bytes()].concat();
    let var = block("Translation", false, &translation, &[]);
    block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[
            block("StringFileInfo", true, &[], &[table]),
            block("VarFileInfo", true, &[], &[var]),
        ],
    )
}
