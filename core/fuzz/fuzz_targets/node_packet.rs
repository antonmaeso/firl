#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| firl_fuzz::targets::node_packet(data));
