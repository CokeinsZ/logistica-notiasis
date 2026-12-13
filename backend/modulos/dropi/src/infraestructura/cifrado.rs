//! Cifrado de los tokens de Dropi (ADR 0009): AES-256-GCM con un nonce aleatorio por cifrado y, como dato
//! asociado, «empresa:cuenta» (un token cifrado copiado a otra fila no se descifra). Se guarda
//! `nonce (12 bytes) ‖ cifrado ‖ etiqueta (16 bytes)` y la versión de la clave, para poder rotarla:
//! `NOTIASIS_CLAVE_CIFRADO` es la actual (versión `NOTIASIS_CLAVE_CIFRADO_VERSION`) y, mientras se rota,
//! `NOTIASIS_CLAVE_CIFRADO_ANTERIOR` descifra lo de la versión anterior (`notiasis rotar-clave-dropi`).

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nucleo::IdEmpresa;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

use crate::aplicacion::puertos::{Cifrado, TokenCifrado};
use crate::dominio::TokenDropi;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorCifrado {
    #[error("{0} debe ser una clave de 32 bytes en base64 (p. ej. openssl rand -base64 32)")]
    ClaveInvalida(&'static str),
    #[error("el token está cifrado con la versión {0} de la clave, que no está configurada")]
    VersionDesconocida(i16),
    #[error("el token no se pudo descifrar (otra clave, otra cuenta o datos dañados)")]
    NoDescifra,
    #[error("no se pudo cifrar")]
    NoCifra,
}

struct Clave {
    version: i16,
    clave: LessSafeKey,
}

/// Las claves de cifrado de los tokens. Su `Debug` no muestra nada de ellas.
pub struct Cifrador {
    actual: Clave,
    anterior: Option<Clave>,
    aleatorio: SystemRandom,
}

impl fmt::Debug for Cifrador {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cifrador")
            .field("version", &self.actual.version)
            .field("con_anterior", &self.anterior.is_some())
            .finish()
    }
}

fn clave(base64: &str, variable: &'static str, version: i16) -> Result<Clave, ErrorCifrado> {
    let bytes = STANDARD
        .decode(base64.trim())
        .map_err(|_| ErrorCifrado::ClaveInvalida(variable))?;
    let clave = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| ErrorCifrado::ClaveInvalida(variable))?;
    Ok(Clave {
        version,
        clave: LessSafeKey::new(clave),
    })
}

fn dato_asociado(empresa: IdEmpresa, cuenta: i64) -> String {
    format!("{empresa}:{cuenta}")
}

impl Cifrador {
    /// `actual`: la clave en base64 y su versión (desde 1). `anterior`: la de la versión anterior, mientras
    /// se rota.
    pub fn nuevo(actual: &str, version: i16, anterior: Option<&str>) -> Result<Self, ErrorCifrado> {
        let actual = clave(actual, "NOTIASIS_CLAVE_CIFRADO", version.max(1))?;
        let anterior = anterior
            .map(|a| clave(a, "NOTIASIS_CLAVE_CIFRADO_ANTERIOR", actual.version - 1))
            .transpose()?;
        Ok(Self {
            actual,
            anterior,
            aleatorio: SystemRandom::new(),
        })
    }

    pub fn version_actual(&self) -> i16 {
        self.actual.version
    }

    /// Cifra con la clave actual. Devuelve lo que se guarda.
    pub fn cifrar(&self, texto: &str, empresa: IdEmpresa, cuenta: i64) -> Result<Vec<u8>, ErrorCifrado> {
        let mut nonce = [0_u8; NONCE_LEN];
        self.aleatorio
            .fill(&mut nonce)
            .map_err(|_| ErrorCifrado::NoCifra)?;
        let mut datos = texto.as_bytes().to_vec();
        self.actual
            .clave
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(dato_asociado(empresa, cuenta).as_bytes()),
                &mut datos,
            )
            .map_err(|_| ErrorCifrado::NoCifra)?;
        let mut guardado = nonce.to_vec();
        guardado.extend(datos);
        Ok(guardado)
    }

    pub fn descifrar(
        &self,
        guardado: &[u8],
        version: i16,
        empresa: IdEmpresa,
        cuenta: i64,
    ) -> Result<String, ErrorCifrado> {
        let clave = if version == self.actual.version {
            &self.actual
        } else {
            self.anterior
                .as_ref()
                .filter(|a| a.version == version)
                .ok_or(ErrorCifrado::VersionDesconocida(version))?
        };
        if guardado.len() <= NONCE_LEN {
            return Err(ErrorCifrado::NoDescifra);
        }
        let (nonce, cifrado) = guardado.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| ErrorCifrado::NoDescifra)?;
        let mut datos = cifrado.to_vec();
        let texto = clave
            .clave
            .open_in_place(
                nonce,
                Aad::from(dato_asociado(empresa, cuenta).as_bytes()),
                &mut datos,
            )
            .map_err(|_| ErrorCifrado::NoDescifra)?;
        String::from_utf8(texto.to_vec()).map_err(|_| ErrorCifrado::NoDescifra)
    }
}

impl Cifrado for Cifrador {
    fn cifrar_token(
        &self,
        token: &TokenDropi,
        empresa: IdEmpresa,
        cuenta: i64,
    ) -> Result<TokenCifrado, String> {
        Ok(TokenCifrado {
            bytes: self
                .cifrar(token.como_texto(), empresa, cuenta)
                .map_err(|e| e.to_string())?,
            version: self.version_actual(),
            final_visible: token.final_visible(),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const CLAVE: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY="; // 32 bytes de prueba
    const OTRA: &str = "ZmVkY2JhOTg3NjU0MzIxMGZlZGNiYTk4NzY1NDMyMTA=";

    fn empresa(n: i64) -> IdEmpresa {
        IdEmpresa::nuevo(n)
    }

    #[test]
    fn cifra_y_descifra_y_cada_cifrado_es_distinto() {
        let c = Cifrador::nuevo(CLAVE, 1, None).unwrap();
        let a = c.cifrar("token-de-prueba-123456", empresa(1), 7).unwrap();
        let b = c.cifrar("token-de-prueba-123456", empresa(1), 7).unwrap();
        assert_ne!(a, b, "nonce aleatorio");
        assert_eq!(a.len(), NONCE_LEN + 22 + 16);
        assert!(!a.windows(5).any(|w| w == b"token"), "no queda en claro");
        assert_eq!(
            c.descifrar(&a, 1, empresa(1), 7).unwrap(),
            "token-de-prueba-123456"
        );
    }

    #[test]
    fn copiado_a_otra_cuenta_o_empresa_no_se_descifra() {
        let c = Cifrador::nuevo(CLAVE, 1, None).unwrap();
        let guardado = c.cifrar("token-de-prueba-123456", empresa(1), 7).unwrap();
        assert_eq!(
            c.descifrar(&guardado, 1, empresa(2), 7),
            Err(ErrorCifrado::NoDescifra)
        );
        assert_eq!(
            c.descifrar(&guardado, 1, empresa(1), 8),
            Err(ErrorCifrado::NoDescifra)
        );
        let mut alterado = guardado.clone();
        let ultimo = alterado.len() - 1;
        alterado[ultimo] ^= 1;
        assert_eq!(
            c.descifrar(&alterado, 1, empresa(1), 7),
            Err(ErrorCifrado::NoDescifra)
        );
        let otra = Cifrador::nuevo(OTRA, 1, None).unwrap();
        assert_eq!(
            otra.descifrar(&guardado, 1, empresa(1), 7),
            Err(ErrorCifrado::NoDescifra)
        );
    }

    #[test]
    fn al_rotar_la_anterior_descifra_lo_viejo_y_se_cifra_con_la_nueva() {
        let vieja = Cifrador::nuevo(CLAVE, 1, None).unwrap();
        let guardado = vieja.cifrar("token-de-prueba-123456", empresa(1), 7).unwrap();
        let rotando = Cifrador::nuevo(OTRA, 2, Some(CLAVE)).unwrap();
        assert_eq!(rotando.version_actual(), 2);
        assert_eq!(
            rotando.descifrar(&guardado, 1, empresa(1), 7).unwrap(),
            "token-de-prueba-123456"
        );
        let nuevo = rotando.cifrar("token-de-prueba-123456", empresa(1), 7).unwrap();
        assert_eq!(
            rotando.descifrar(&nuevo, 2, empresa(1), 7).unwrap(),
            "token-de-prueba-123456"
        );
        let sin_anterior = Cifrador::nuevo(OTRA, 2, None).unwrap();
        assert_eq!(
            sin_anterior.descifrar(&guardado, 1, empresa(1), 7),
            Err(ErrorCifrado::VersionDesconocida(1))
        );
    }

    #[test]
    fn una_clave_que_no_es_de_32_bytes_no_sirve() {
        for mala in ["", "no-es-base64", "MDEyMzQ1Njc4OQ=="] {
            assert_eq!(
                Cifrador::nuevo(mala, 1, None).unwrap_err(),
                ErrorCifrado::ClaveInvalida("NOTIASIS_CLAVE_CIFRADO")
            );
        }
        assert_eq!(
            Cifrador::nuevo(CLAVE, 2, Some("corta")).unwrap_err(),
            ErrorCifrado::ClaveInvalida("NOTIASIS_CLAVE_CIFRADO_ANTERIOR")
        );
        assert!(!format!("{:?}", Cifrador::nuevo(CLAVE, 1, None).unwrap()).contains(CLAVE));
    }
}
