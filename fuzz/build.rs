fn main() {
    // The diff_* targets compare against the system libfontconfig. Every
    // target links this crate, so the library and its .pc file
    // (fontconfig on Arch, libfontconfig-dev on Debian/Ubuntu) are needed
    // even for parse_str.
    pkg_config::probe_library("fontconfig")
        .expect("libfontconfig with its pkg-config file is required");
}
