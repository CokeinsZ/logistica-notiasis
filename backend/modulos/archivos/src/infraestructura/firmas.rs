//! Firmas de los enlaces de descarga: HMAC-SHA256 de `<empresa>.<archivo>.<vence>` con una clave derivada
//! (HKDF) de `NOTIASIS_CLAVE_CIFRADO`; no se usa la misma clave para dos cosas. Al rotar esa clave, los enlaces
//! vigentes dejan de servir (duran una hora y la pantalla los pide de nuevo).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use nucleo::IdEmpresa;
use ring::{hkdf, hmac};

use crate::aplicacion::puertos::Firmas;

/// Separa esta clave de cualquier otra derivada de la misma.
const ETIQUETA: &[u8] = b"notiasis-archivos-v1";

pub(crate) struct FirmasHmac {
    clave: hmac::Key,
}

impl std::fmt::Debug for FirmasHmac {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FirmasHmac(***)")
    }
}

impl FirmasHmac {
    /// `secreto`: los 32 bytes de la clave de la aplicación.
    pub(crate) fn nuevas(secreto: &[u8]) -> Self {
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, ETIQUETA).extract(secreto);
        let clave = match prk.expand(&[b"enlaces de descarga"], hmac::HMAC_SHA256) {
            Ok(okm) => hmac::Key::from(okm),
            // 32 bytes siempre se pueden derivar; por si acaso, la clave sale directa del PRK.
            Err(_) => hmac::Key::new(hmac::HMAC_SHA256, secreto),
        };
        Self { clave }
    }
}

fn mensaje(empresa: IdEmpresa, archivo: i64, vence: i64) -> String {
    format!("{}.{archivo}.{vence}", empresa.valor())
}

impl Firmas for FirmasHmac {
    fn firmar(&self, empresa: IdEmpresa, archivo: i64, vence: i64) -> String {
        URL_SAFE_NO_PAD.encode(hmac::sign(
            &self.clave,
            mensaje(empresa, archivo, vence).as_bytes(),
        ))
    }

    fn verificar(&self, empresa: IdEmpresa, archivo: i64, vence: i64, firma: &str) -> bool {
        URL_SAFE_NO_PAD.decode(firma).is_ok_and(|bytes| {
            hmac::verify(&self.clave, mensaje(empresa, archivo, vence).as_bytes(), &bytes).is_ok()
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_firma_ata_empresa_archivo_y_vencimiento() {
        let firmas = FirmasHmac::nuevas(&[7; 32]);
        let empresa = IdEmpresa::nuevo(3);
        let firma = firmas.firmar(empresa, 10, 1_000);
        assert!(firmas.verificar(empresa, 10, 1_000, &firma));
        assert!(!firmas.verificar(IdEmpresa::nuevo(4), 10, 1_000, &firma));
        assert!(!firmas.verificar(empresa, 11, 1_000, &firma));
        assert!(!firmas.verificar(empresa, 10, 1_001, &firma));
        assert!(!firmas.verificar(empresa, 10, 1_000, "no-es-base64!"));
        assert!(!firmas.verificar(empresa, 10, 1_000, ""));
        // Otra clave, otra firma.
        assert!(!FirmasHmac::nuevas(&[8; 32]).verificar(empresa, 10, 1_000, &firma));
    }
}
