//! Cálculo del límite dinámico de tmpfs (§5).

use crate::error::{DevboxError, Result};

const GIB: u64 = 1024 * 1024 * 1024;

/// Tope adicional conservador de v1, pensado para el presupuesto de una USB
/// de 32GB. v2 no aplica este tope.
pub const V1_TMPFS_CAP: u64 = 8 * GIB;

/// Mínimo utilizable de tmpfs; por debajo de esto se recomienda fallback (§5).
pub const MIN_USABLE: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct MemInfo {
    pub total: u64,
    pub available: u64,
}

impl MemInfo {
    /// Lee `/proc/meminfo`. Los valores vienen en KiB.
    pub fn read() -> Result<MemInfo> {
        let text = std::fs::read_to_string("/proc/meminfo")
            .map_err(|e| DevboxError::io("/proc/meminfo", e))?;
        let mut total = None;
        let mut available = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total = parse_kib(rest);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                available = parse_kib(rest);
            }
        }
        let total = total
            .ok_or_else(|| DevboxError::other("MemTotal ausente en /proc/meminfo"))?;
        // MemAvailable existe desde Linux 3.14; si falta, usar total como cota.
        let available = available.unwrap_or(total);
        Ok(MemInfo { total, available })
    }
}

fn parse_kib(s: &str) -> Option<u64> {
    let kib: u64 = s.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kib * 1024)
}

/// Modo de storage, relevante para saber si aplica el tope de v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Usb,
    Local,
}

#[derive(Debug, Clone, Copy)]
pub struct TmpfsLimit {
    /// Límite vigente en bytes.
    pub bytes: u64,
    /// ¿El resultado quedó por debajo de MIN_USABLE?
    pub too_small: bool,
    /// Reserva mínima intocable calculada.
    pub reserve: u64,
}

/// Aplica la fórmula de §5.
///
/// ```text
/// reserva_minima  = max(2 GB, 20% de ram_total)
/// limite_calculado = min(50% de ram_total, ram_disponible - reserva_minima)
/// limite_v1 = min(limite_calculado, tope_fijo_v1)
/// limite_v2 = limite_calculado
/// ```
///
/// `override_bytes` permite al usuario fijar su propio límite (config §5); si
/// está presente se usa tal cual, saltando la fórmula, pero se sigue marcando
/// `too_small` si es ridículamente bajo.
pub fn compute_limit(mem: MemInfo, mode: Mode, override_bytes: Option<u64>) -> TmpfsLimit {
    let reserve = std::cmp::max(2 * GIB, mem.total / 5);

    if let Some(bytes) = override_bytes {
        return TmpfsLimit {
            bytes,
            too_small: bytes < MIN_USABLE,
            reserve,
        };
    }

    let half_total = mem.total / 2;
    // ram_disponible - reserva, saturando en 0 para no hacer underflow.
    let avail_minus_reserve = mem.available.saturating_sub(reserve);
    let mut limit = std::cmp::min(half_total, avail_minus_reserve);

    if mode == Mode::Usb {
        limit = std::cmp::min(limit, V1_TMPFS_CAP);
    }

    TmpfsLimit {
        bytes: limit,
        too_small: limit < MIN_USABLE,
        reserve,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_no_cap_v1_capped() {
        // 32 GB total, 24 GB disponibles.
        let mem = MemInfo {
            total: 32 * GIB,
            available: 24 * GIB,
        };
        let v2 = compute_limit(mem, Mode::Local, None);
        // reserva = max(2GB, 6.4GB) = 6.4GB; avail-reserve = 17.6GB;
        // half_total = 16GB -> min = 16GB.
        assert_eq!(v2.bytes, 16 * GIB);
        assert!(!v2.too_small);

        let v1 = compute_limit(mem, Mode::Usb, None);
        assert_eq!(v1.bytes, V1_TMPFS_CAP); // capado a 8GB.
    }

    #[test]
    fn low_ram_flagged_too_small() {
        let mem = MemInfo {
            total: 2 * GIB,
            available: 512 * 1024 * 1024,
        };
        let r = compute_limit(mem, Mode::Local, None);
        assert!(r.too_small);
    }

    #[test]
    fn override_respected() {
        let mem = MemInfo { total: 16 * GIB, available: 12 * GIB };
        let r = compute_limit(mem, Mode::Local, Some(3 * GIB));
        assert_eq!(r.bytes, 3 * GIB);
        assert!(!r.too_small);
    }
}
