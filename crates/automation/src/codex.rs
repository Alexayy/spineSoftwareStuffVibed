//! Print (never write) a client configuration for this exact installation.
use crate::{err, workspace::Workspace};
use luma_core::Result;
use std::{env, path::Path};

fn string(s: &str) -> String {
    // JSON string escaping is a subset of TOML basic-string escaping here.
    serde_json::to_string(s)
        .unwrap()
        .replace('\u{7f}', "\\u007f")
}
fn utf8(p: &Path) -> Result<&str> {
    p.to_str()
        .ok_or_else(|| "The Codex configuration needs UTF-8 paths".into())
}

pub fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_none_or(|v| v != "--codex-config") {
        if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
            eprintln!(
                "Print Codex settings without editing any file:\nluma-mcp --codex-config --workspace EXISTING_DIR\nluma-mcp --codex-config --live-stdio [FILE.rigproj]"
            );
        }
        return crate::protocol::run();
    }
    let mut exe = env::current_exe().map_err(err)?;
    let (name,argv)=match &args[1..]{
        [mode,root] if mode=="--workspace"=>{
            Workspace::new(Path::new(root),false)?;
            let absolute=std::path::absolute(root).map_err(err)?;
            ("luma",vec!["--stdio".into(),"--workspace".into(),utf8(&absolute)?.to_owned()])
        }
        [mode,rest @ ..] if mode=="--live-stdio" && rest.len()<2=>{
            let desktop=exe.with_file_name(format!("luma-studio{}",env::consts::EXE_SUFFIX));
            if desktop.is_file(){exe=desktop;}
            else if !exe.file_stem().is_some_and(|s|s=="luma-portable"){
                return Err("Place the luma-studio executable beside luma-mcp to use live mode".into())
            }
            let mut args=vec!["--live-stdio".to_string()];
            if let [file]=rest {
                let file=std::path::absolute(file).map_err(err)?;
                if !file.is_file() {return Err("Choose an existing project".into());}
                args.push(utf8(&file)?.to_owned());
            }
            ("luma_live",args)
        }
        _=>return Err("Expected --codex-config --workspace EXISTING_DIR or --codex-config --live-stdio [FILE.rigproj]".into())
    };
    println!(
        "[mcp_servers.{name}]\ncommand = {}\nargs = [{}]\nstartup_timeout_sec = 30\ntool_timeout_sec = 120",
        string(utf8(&exe)?),
        argv.iter()
            .map(|s| string(s))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}
