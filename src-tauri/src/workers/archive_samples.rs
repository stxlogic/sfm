// Independent Python tarfile USTAR fixture, one nested file and two end blocks.
// Keep the plain TAR compressed in the test source to avoid padding.
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::Read;

pub fn tar_samples() -> [(&'static str, Vec<u8>); 2] {
    let xz = STANDARD.decode("/Td6WFoAAATm1rRGAgAhARYAAAB0L+Wj4Af/AFFdADcZSs4f8hF26yIr5eqiuSv6Iaq7JaD/h0YOaWd7i/3Vpfk+Zud0w02Kf9CRZtt9uBw6K/uzzj+RGv/htiWowTZ1WUUpbMP/VEL2tjN8e9d+AAAAAAAx9sgvlKKFSwABbYAQAAAAVC/AlrHEZ/sCAAAAAARZWg==").unwrap();
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(&STANDARD.decode("H4sIAAAAAAAC/8tLLS5JTdEvSi3ILyrRK6koYaA+MAACMxMTMA0E6LSBgSESGyRuaGhkbsSgYMBAB1BaXJJYBLSeYWSCtMyKktKiVC6GUTAKRsEoGAUjCgAAooORcAAIAAA=").unwrap()[..]).read_to_end(&mut tar).unwrap();
    [("bundle.TAR", tar), ("bundle.TAR.XZ", xz)]
}
