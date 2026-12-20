//! Isolated probe. It must never apply a worker policy to Cargo's test runner.
#[path = "../src/plugins/background/sandbox.rs"]
mod sandbox;
fn main() {
    let exe = std::env::current_exe().unwrap();
    if std::env::args().nth(1).as_deref() != Some("--probe") {
        let result = std::process::Command::new(exe)
            .arg("--probe")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "worker sandbox probe failed: {:?}",
            result.status
        );
        assert_eq!(result.stdout, b"restricted\n");
        return;
    }
    assert!(std::fs::File::open(&exe).is_ok());
    assert!(sandbox::enter());
    #[cfg(unix)]
    {
        assert!(std::fs::File::open(&exe).is_err());
        assert!(std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).is_err());
        assert!(std::process::Command::new("/bin/true").status().is_err());
    }
    #[cfg(windows)]
    {
        assert!(
            std::process::Command::new("cmd.exe")
                .args(["/c", "exit", "0"])
                .status()
                .is_err()
        );
    }
    println!("restricted");
}
