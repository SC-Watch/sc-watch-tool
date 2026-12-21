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
        "reader {} scale {} zero {} layers {} attention {}",
        r.design,
        r.in_scale,
        r.zero_point,
        r.layers.len(),
        r.attention
    );
    for l in &r.layers {
        eprintln!(
            "  {} {}x{} {}x{} pad {},{} dil {} relu {} residual {} pool {}x{}",
            l.name,
            l.o,
            l.i,
            l.kh,
            l.kw,
            l.pad_y,
            l.pad_x,
            l.dil_x,
            l.relu,
            l.residual,
            l.pool_h,
            l.pool_w
        );
    }
}
