//! Secretos: contraseñas con Argon2id, tokens aleatorios (sesiones, enlaces, invitaciones) y su
//! huella SHA-256, que es lo único que se guarda de ellos.

use std::fmt;
use std::sync::OnceLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum ErrorSeguridad {
    #[error("no se pudo calcular la huella de la contraseña")]
    Contrasena,
    #[error("el sistema no entregó números aleatorios")]
    Aleatoriedad,
}

/// Argon2id con los parámetros que recomienda OWASP: 19 MiB, 2 pasadas, 1 hilo.
fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::DEFAULT)
}

/// Calcula la huella de una contraseña (en un hilo aparte: tarda decenas de milisegundos).
pub async fn cifrar_contrasena(contrasena: String) -> Result<String, ErrorSeguridad> {
    tokio::task::spawn_blocking(move || {
        argon2()
            .hash_password(contrasena.as_bytes())
            .map(|huella| huella.to_string())
            .map_err(|_| ErrorSeguridad::Contrasena)
    })
    .await
    .map_err(|_| ErrorSeguridad::Contrasena)?
}

/// Huella de una contraseña al azar: con ella se verifica cuando la cuenta no existe o aún no
/// tiene contraseña, para que la respuesta tarde lo mismo y no revele si la cuenta existe.
fn huella_ficticia() -> Option<&'static str> {
    static FICTICIA: OnceLock<Option<String>> = OnceLock::new();
    FICTICIA
        .get_or_init(|| {
            let mut bytes = [0_u8; 24];
            getrandom::fill(&mut bytes).ok()?;
            argon2()
                .hash_password(URL_SAFE_NO_PAD.encode(bytes).as_bytes())
                .ok()
                .map(|h| h.to_string())
        })
        .as_deref()
}

/// Verifica una contraseña contra su huella guardada. Sin huella, siempre es `false` (pero tarda
/// lo mismo que una verificación real).
pub async fn verificar_contrasena(contrasena: String, guardada: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || {
        let existe = guardada.is_some();
        let huella = match &guardada {
            Some(huella) => huella.as_str(),
            None => match huella_ficticia() {
                Some(ficticia) => ficticia,
                None => return false,
            },
        };
        let coincide = PasswordHash::new(huella)
            .is_ok_and(|h| argon2().verify_password(contrasena.as_bytes(), &h).is_ok());
        existe && coincide
    })
    .await
    .unwrap_or(false)
}

/// Un token nuevo: el valor va a la persona (cookie o enlace) y solo la huella a la base.
pub struct TokenNuevo {
    pub valor: String,
    pub huella: [u8; 32],
}

impl fmt::Debug for TokenNuevo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenNuevo(***)")
    }
}

/// 32 bytes aleatorios en base64url (43 caracteres).
pub fn token_nuevo() -> Result<TokenNuevo, ErrorSeguridad> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ErrorSeguridad::Aleatoriedad)?;
    let valor = URL_SAFE_NO_PAD.encode(bytes);
    Ok(TokenNuevo {
        huella: huella(&valor),
        valor,
    })
}

/// SHA-256 de un token. Un token mal formado simplemente no coincide con ninguna huella.
pub fn huella(valor: &str) -> [u8; 32] {
    Sha256::digest(valor.as_bytes()).into()
}

/// ¿Tiene forma de token (43 caracteres base64url)? Evita consultas con basura.
pub fn parece_token(valor: &str) -> bool {
    valor.len() == 43
        && valor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[tokio::test]
    async fn la_contrasena_se_verifica_y_la_huella_es_argon2id() {
        let huella = cifrar_contrasena("una clave bien larga".into()).await.unwrap();
        assert!(huella.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(verificar_contrasena("una clave bien larga".into(), Some(huella.clone())).await);
        assert!(!verificar_contrasena("otra clave bien larga".into(), Some(huella)).await);
    }

    #[tokio::test]
    async fn sin_huella_nunca_coincide() {
        assert!(!verificar_contrasena("cualquier cosa".into(), None).await);
        assert!(!verificar_contrasena("x".into(), Some("no es una huella".into())).await);
    }

    #[test]
    fn los_tokens_son_aleatorios_y_su_huella_es_estable() {
        let a = token_nuevo().unwrap();
        let b = token_nuevo().unwrap();
        assert_ne!(a.valor, b.valor);
        assert!(parece_token(&a.valor));
        assert_eq!(huella(&a.valor), a.huella);
        assert_eq!(format!("{a:?}"), "TokenNuevo(***)");
        assert!(!parece_token("corto"));
    }
}
