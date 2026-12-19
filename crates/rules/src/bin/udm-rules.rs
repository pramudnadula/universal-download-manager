//! For people who publish site rules: makes a signing key and signs a file.

use std::{fs, io::Write, process::ExitCode};

fn run(args: &[String]) -> Result<String, String> {
    let text = |e: std::io::Error| e.to_string();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["keygen", path] => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|e| e.to_string())?;
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            options.open(path).and_then(|mut f| f.write_all(udm_rules::hex(&key).as_bytes())).map_err(text)?;
            Ok(format!("Signing key saved to {path}. Keep it secret and backed up."))
        }
        ["sign", key, rules, out] => {
            let key = udm_rules::unhex(&fs::read_to_string(key).map_err(text)?).ok_or("the key file is not valid")?;
            let signed = udm_rules::sign(&fs::read_to_string(rules).map_err(text)?, &key).map_err(|e| e.to_string())?;
            fs::write(out, signed).map_err(text)?;
            Ok(format!("Signed rules saved to {out}."))
        }
        _ => Err("usage: udm-rules keygen KEY_FILE | udm-rules sign KEY_FILE RULES.json OUTPUT.json".into()),
    }
}

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(m) => {
            println!("{m}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
