use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

const PROPERTIES: &str = "../PROPERTY.md";
const RESOURCE_TEMPLATE: &str = "../Property/dll.rc.in";

pub fn compile(section: &str, internal_name: &str) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROPERTIES}");
    println!("cargo::rerun-if-changed={RESOURCE_TEMPLATE}");
    println!("cargo::rerun-if-env-changed=RC");
    println!("cargo::rerun-if-env-changed=WindowsSdkVerBinPath");

    let architecture = match env::var("TARGET")?.as_str() {
        "x86_64-pc-windows-msvc" => "AMD64",
        "aarch64-pc-windows-msvc" => "ARM64",
        _ => return Ok(()),
    };

    let properties = fs::read_to_string(PROPERTIES)?;
    let mut fields = BTreeMap::new();
    let mut in_section = false;
    for line in properties.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            in_section = line
                .strip_prefix("## ")
                .is_some_and(|value| value.trim() == section);
        } else if in_section && let Some((key, value)) = line.split_once('：') {
            fields.insert(key.trim(), value.trim());
        }
    }

    let required = |key| {
        fields
            .get(key)
            .copied()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("PROPERTY.md [{section}] is missing {key}"),
                )
            })
    };
    if required("类型")? != "动态链接库" {
        return Err(format!("{internal_name} must be declared a DLL in PROPERTY.md").into());
    }

    let file_version = required("文件版本")?;
    let product_version = required("产品版本")?;
    let mut flags = u32::from(env::var("PROFILE")? == "debug");
    if file_version.split_whitespace().nth(1).is_some() {
        flags |= 2; // VS_FF_PRERELEASE
    }
    let dll_name = format!("{internal_name}.{architecture}.dll");

    let mut source = fs::read_to_string(RESOURCE_TEMPLATE)?;
    for (marker, value) in [
        ("@FILE_VERSION@", version_numbers(file_version)?),
        ("@PRODUCT_VERSION@", version_numbers(product_version)?),
        ("@FILE_FLAGS@", format!("{flags}L")),
        ("@FILE_VERSION_TEXT@", rc_string(file_version)),
        ("@PRODUCT_VERSION_TEXT@", rc_string(product_version)),
        ("@AUTHOR@", rc_string(required("作者")?)),
        ("@COMPANY@", rc_string(required("公司")?)),
        ("@PRODUCT_NAME@", rc_string(required("产品名称")?)),
        ("@COPYRIGHT@", rc_string(required("版权")?)),
        ("@INTERNAL_NAME@", rc_string(internal_name)),
        ("@DLL_NAME@", dll_name),
    ] {
        source = source.replace(marker, &value);
    }

    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing Cargo OUT_DIR")?);
    let rc_path = output.join(format!("{section}.rc"));
    let res_path = output.join(format!("{section}.res"));
    fs::write(&rc_path, source)?;

    let compiler = resource_compiler();
    let status = Command::new(&compiler)
        .args(["/nologo", "/c", "65001", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .map_err(|error| {
            format!(
                "cannot run {}: {error}. Install the Windows SDK or set RC.",
                compiler.display()
            )
        })?;
    if !status.success() {
        return Err(format!("Windows resource compiler exited with {status}").into());
    }
    println!("cargo::rustc-link-arg-cdylib={}", res_path.display());
    Ok(())
}

fn version_numbers(version: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut parts = [0_u16; 4];
    let number = version
        .split_whitespace()
        .next()
        .ok_or("empty Windows version")?;
    for (index, part) in number.split('.').enumerate() {
        *parts
            .get_mut(index)
            .ok_or("Windows versions have at most four numeric parts")? = part.parse()?;
    }
    Ok(parts.map(|part| part.to_string()).join(","))
}

fn rc_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\"\"")
}

fn resource_compiler() -> PathBuf {
    if let Some(compiler) = env::var_os("RC") {
        return compiler.into();
    }

    let host = match env::var("HOST").as_deref() {
        Ok("aarch64-pc-windows-msvc") => "arm64",
        _ => "x64",
    };
    let sdk_compiler = |bin: &Path| bin.join(host).join("rc.exe");
    if let Some(bin) = env::var_os("WindowsSdkVerBinPath") {
        let compiler = sdk_compiler(Path::new(&bin));
        if compiler.is_file() {
            return compiler;
        }
    }
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            let compiler = directory.join("rc.exe");
            if compiler.is_file() {
                return compiler;
            }
        }
    }

    let sdk_root = env::var_os("ProgramFiles(x86)").or_else(|| env::var_os("ProgramFiles"));
    if let Some(root) = sdk_root {
        let bin = PathBuf::from(root)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if let Ok(entries) = fs::read_dir(bin) {
            let mut versions: Vec<_> = entries.flatten().collect();
            versions.sort_by_key(|entry| sdk_version(entry.file_name()));
            for entry in versions.into_iter().rev() {
                let compiler = sdk_compiler(&entry.path());
                if compiler.is_file() {
                    return compiler;
                }
            }
        }
    }
    PathBuf::from("rc.exe")
}

fn sdk_version(name: OsString) -> Vec<u32> {
    name.to_string_lossy()
        .split('.')
        .map_while(|part| part.parse().ok())
        .collect()
}
