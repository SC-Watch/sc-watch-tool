mod signal;

#[test]
fn the_shipped_mining_models_load() {
    let m = signal::models();
    let f = &m.finder.file;
    eprintln!(
        "finder v{} {} work_scale {} line {} stride {} pad {} peak {} channels {:?} heads {}",
        f.version,
        f.design,
        f.work_scale,
        f.line_at_1440,
        f.stride,
        f.pad_multiple,
        f.peak_kernel,
        f.channels,
        f.heads.join(",")
    );
    let r = &m.reader.file;
    eprintln!(
        "reader {} charset {:?} height {} base {} above {} below {} side {} scale {} multiple {}",
        r.design,
        r.charset.iter().collect::<String>(),
        r.height,
        r.base_height,
        r.above,
        r.below,
        r.side,
        r.scale,
        r.width_multiple
    );
}
