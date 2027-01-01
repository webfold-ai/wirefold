//! Boundary-only reference for paired.py. Build against fastcdc =4.0.1.
fn main() {
    let bytes = std::fs::read(std::env::args_os().nth(1).unwrap()).unwrap();
    for c in fastcdc::v2020::FastCDC::new(&bytes, 16384, 65536, 262144) {
        println!("{} {}", c.offset, c.length);
    }
}
