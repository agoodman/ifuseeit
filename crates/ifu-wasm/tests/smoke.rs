//! Smoke test of the bindings under a real JS engine:
//! `wasm-pack test --node crates/ifu-wasm`.
#![cfg(target_arch = "wasm32")]

use ifu_core::synthetic::SyntheticDisk;
use ifu_wasm::*;
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

fn get(v: &JsValue, key: &str) -> JsValue {
    js_sys::Reflect::get(v, &JsValue::from_str(key)).unwrap()
}

#[wasm_bindgen_test]
fn load_render_and_fit() {
    let disk = SyntheticDisk {
        nx: 24,
        ny: 24,
        ..SyntheticDisk::default()
    };
    let bytes = disk.to_logcube_fits("1-2");
    let mut loader = CubeLoader::new();
    for chunk in bytes.chunks(65_536 + 3) {
        loader.push(chunk).unwrap();
    }
    let cube = loader.finish().unwrap();
    assert_eq!((cube.nx(), cube.ny(), cube.nchan()), (24, 24, disk.nchan));
    assert_eq!(cube.wavelengths().len(), disk.nchan);

    let opts = js_sys::JSON::parse(
        r#"{"colormap":"inferno","stretch":"asinh","limits":{"kind":"percentile","lo":1,"hi":99.5}}"#,
    )
    .unwrap();
    let img = render_rgba(&cube.slice(100, 1), 24, 24, opts).unwrap();
    assert_eq!(img.rgba().0.len(), 24 * 24 * 4);
    assert!(img.hi() > img.lo());
    assert_eq!(
        spectrum_envelope(&cube.integrated_spectrum(), 0, disk.nchan, 50).len(),
        150
    );
    assert_eq!(
        colormap_lut(JsValue::from_str("viridis")).unwrap().len(),
        768
    );

    let fit_opts = js_sys::JSON::parse(&format!(
        r#"{{"z":{},"snrMin":3,"inclination":{{"mode":"free"}},"axisRatio":null,"effectiveRadiusArcsec":4.0,"clipSigma":3}}"#,
        disk.z
    ))
    .unwrap();
    let result = cube.fit_rotation(fit_opts).unwrap();
    assert_eq!(get(&result, "status").as_string().as_deref(), Some("ok"));
    let fit = get(&result, "fit");
    assert!(get(&get(&fit, "vmaxKms"), "value").as_f64().unwrap() > 150.0);
}
