use base64::Engine;
use std::io::Read;

fn random(n: usize) -> Vec<u8> {
    let mut f = std::fs::File::open("/dev/urandom").expect("urandom");
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).expect("urandom");
    buf
}

fn main() {
    let ui = std::env::args().nth(1).or_else(|| std::env::var("ORBIT_UI").ok()).unwrap_or_else(|| "../web/dist".to_string());
    let ui = std::fs::canonicalize(&ui).unwrap_or_else(|_| panic!("the built page is not at {ui}; run npm run build in web/ or pass its directory"));
    let given = std::env::var_os("ORBIT_LOCAL_DATA").map(std::path::PathBuf::from);
    let dir = given.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("orbit-local-dev-{}", std::process::id())));
    let key: [u8; 32] = match std::env::var("ORBIT_LOCAL_KEY") {
        Ok(k) => base64::engine::general_purpose::STANDARD.decode(k.trim()).ok().and_then(|k| k.try_into().ok()).expect("ORBIT_LOCAL_KEY is not 32 bytes of base64"),
        Err(_) => random(32).try_into().unwrap(),
    };
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random(32));
    let config = orbit_local::Config {
        data_dir: dir.clone(),
        data_key: key,
        token: token.clone(),
        ui_dir: Some(ui),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: "linux".to_string(),
    };
    let port = orbit_local::start(config).unwrap_or_else(|e| panic!("{e}"));
    println!("http://127.0.0.1:{port}/enter?k={token}");
    let mut line = String::new();
    if !matches!(std::io::stdin().read_line(&mut line), Ok(n) if n > 0) {
        loop {
            std::thread::park();
        }
    }
    orbit_local::stop();
    if given.is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}
