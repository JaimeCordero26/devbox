//! Formateo de salida: texto humano por defecto, JSON opcional (§8, §21).

use serde_json::Value;

/// Imprime un objeto JSON en modo `--json`, o ejecuta el closure de texto en
/// modo humano.
pub fn emit(json: bool, value: Value, human: impl FnOnce()) {
    if json {
        println!("{}", serde_json::to_string(&value).unwrap_or_default());
    } else {
        human();
    }
}

/// Éxito simple con un mensaje.
pub fn ok_msg(json: bool, msg: &str) {
    emit(json, serde_json::json!({ "ok": true, "message": msg }), || {
        println!("{msg}");
    });
}
