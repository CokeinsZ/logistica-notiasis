//! Reglas puras del módulo: qué archivos se reciben y con qué nombre se muestran.
//!
//! - El tipo sale del **contenido** (los primeros bytes), nunca del nombre ni de lo que diga el navegador:
//!   JPEG, PNG, WebP o PDF.
//! - Hasta 10 MB.
//! - El nombre que envía la persona solo se muestra (sin carpetas, sin caracteres de control, hasta 200
//!   caracteres); en el disco el archivo va con un nombre aleatorio.

use nucleo::texto::espacios_simples;

/// 10 MB: una foto de celular o un PDF de un banco caben de sobra.
pub(crate) const TAMANO_MAXIMO: usize = 10 * 1024 * 1024;
/// Largo máximo del nombre que se muestra.
pub(crate) const LARGO_NOMBRE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipoArchivo {
    Jpeg,
    Png,
    Webp,
    Pdf,
}

impl TipoArchivo {
    /// Por los primeros bytes del contenido.
    pub(crate) fn del_contenido(contenido: &[u8]) -> Option<Self> {
        if contenido.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if contenido.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if contenido.get(0..4) == Some(b"RIFF".as_slice())
            && contenido.get(8..12) == Some(b"WEBP".as_slice())
        {
            Some(Self::Webp)
        } else if contenido.starts_with(b"%PDF-") {
            Some(Self::Pdf)
        } else {
            None
        }
    }

    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
            Self::Pdf => "application/pdf",
        }
    }

    /// La extensión de su nombre: `jpg`, `png`, `webp` o `pdf`.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Pdf => "pdf",
        }
    }

    pub(crate) fn de_mime(mime: &str) -> Option<Self> {
        [Self::Jpeg, Self::Png, Self::Webp, Self::Pdf]
            .into_iter()
            .find(|t| t.mime() == mime)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ArchivoInvalido {
    #[error("El archivo está vacío.")]
    Vacio,
    #[error("El archivo pesa más de 10 MB. Envía una foto más liviana o un PDF más pequeño.")]
    Grande,
    #[error("Solo se reciben fotos (JPG, PNG o WebP) o PDF.")]
    Tipo,
}

/// El tipo de un archivo que se puede recibir.
pub(crate) fn tipo_de(contenido: &[u8]) -> Result<TipoArchivo, ArchivoInvalido> {
    if contenido.is_empty() {
        return Err(ArchivoInvalido::Vacio);
    }
    if contenido.len() > TAMANO_MAXIMO {
        return Err(ArchivoInvalido::Grande);
    }
    TipoArchivo::del_contenido(contenido).ok_or(ArchivoInvalido::Tipo)
}

/// El nombre para mostrar: sin la carpeta, sin caracteres de control y hasta 200 caracteres. `None` si no
/// queda nada.
pub(crate) fn nombre_para_mostrar(nombre: Option<&str>) -> Option<String> {
    let nombre = nombre?;
    let sin_carpeta = nombre.rsplit(['/', '\\']).next().unwrap_or(nombre);
    let limpio: String = sin_carpeta
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let limpio = espacios_simples(&limpio);
    let recortado: String = limpio.chars().take(LARGO_NOMBRE).collect();
    let recortado = recortado.trim().to_owned();
    (!recortado.is_empty()).then_some(recortado)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_tipo_sale_del_contenido() {
        assert_eq!(tipo_de(&[0xFF, 0xD8, 0xFF, 0xE0, 1, 2]), Ok(TipoArchivo::Jpeg));
        assert_eq!(tipo_de(b"\x89PNG\r\n\x1a\n...."), Ok(TipoArchivo::Png));
        assert_eq!(tipo_de(b"RIFF\x10\0\0\0WEBPVP8 "), Ok(TipoArchivo::Webp));
        assert_eq!(tipo_de(b"%PDF-1.7\n"), Ok(TipoArchivo::Pdf));
        assert_eq!(tipo_de(b"RIFF\x10\0\0\0WAVEfmt "), Err(ArchivoInvalido::Tipo));
        assert_eq!(tipo_de(b"<svg xmlns=..."), Err(ArchivoInvalido::Tipo));
        assert_eq!(tipo_de(b"GIF89a"), Err(ArchivoInvalido::Tipo));
        assert_eq!(tipo_de(b""), Err(ArchivoInvalido::Vacio));
        let mut grande = b"%PDF-".to_vec();
        grande.resize(TAMANO_MAXIMO + 1, 0);
        assert_eq!(tipo_de(&grande), Err(ArchivoInvalido::Grande));
        grande.truncate(TAMANO_MAXIMO);
        assert_eq!(tipo_de(&grande), Ok(TipoArchivo::Pdf));
    }

    #[test]
    fn el_mime_va_y_vuelve() {
        for tipo in [
            TipoArchivo::Jpeg,
            TipoArchivo::Png,
            TipoArchivo::Webp,
            TipoArchivo::Pdf,
        ] {
            assert_eq!(TipoArchivo::de_mime(tipo.mime()), Some(tipo));
        }
        assert_eq!(TipoArchivo::de_mime("image/gif"), None);
    }

    #[test]
    fn el_nombre_se_limpia() {
        assert_eq!(
            nombre_para_mostrar(Some("C:\\fotos\\recibo.jpg")).as_deref(),
            Some("recibo.jpg")
        );
        assert_eq!(
            nombre_para_mostrar(Some("../../etc/passwd")).as_deref(),
            Some("passwd")
        );
        assert_eq!(
            nombre_para_mostrar(Some("pago\n  de\tLaura.pdf")).as_deref(),
            Some("pago de Laura.pdf")
        );
        assert_eq!(nombre_para_mostrar(Some("carpeta/")), None);
        assert_eq!(nombre_para_mostrar(Some("   ")), None);
        assert_eq!(nombre_para_mostrar(None), None);
        let largo = "ñ".repeat(300);
        assert_eq!(
            nombre_para_mostrar(Some(&largo)).map(|n| n.chars().count()),
            Some(LARGO_NOMBRE)
        );
    }
}
