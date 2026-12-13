//! El contenido de los archivos en el disco: `<carpeta>/<empresa>/<32 caracteres hexadecimales al azar>`.
//! El nombre nunca sale de lo que envía la persona, así que no hay rutas raras.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa};

use crate::aplicacion::puertos::Almacen;

#[derive(Debug, Clone)]
pub(crate) struct Disco {
    carpeta: PathBuf,
}

impl Disco {
    pub(crate) fn en(carpeta: PathBuf) -> Self {
        Self { carpeta }
    }

    /// Solo rutas que hizo [`Disco::escribir`]: `<número>/<hexadecimal>`.
    fn completa(&self, ruta: &str) -> Result<PathBuf, ErrorPersistencia> {
        let valida = ruta.split_once('/').is_some_and(|(empresa, nombre)| {
            !empresa.is_empty()
                && empresa.bytes().all(|b| b.is_ascii_digit())
                && nombre.len() == 32
                && nombre.bytes().all(|b| b.is_ascii_hexdigit())
        });
        if valida {
            Ok(self.carpeta.join(ruta))
        } else {
            Err(ErrorPersistencia::Otro(format!(
                "ruta de archivo inesperada: {ruta}"
            )))
        }
    }

    /// Si el contenido de `ruta` está en esta carpeta.
    pub(crate) async fn tiene(&self, ruta: &str) -> Result<bool, ErrorPersistencia> {
        let completa = self.completa(ruta)?;
        tokio::fs::try_exists(&completa)
            .await
            .map_err(|e| error_de_disco("revisar", &completa, &e))
    }

    /// Borra el contenido de `ruta`. Devuelve si estaba.
    pub(crate) async fn quitar(&self, ruta: &str) -> Result<bool, ErrorPersistencia> {
        let completa = self.completa(ruta)?;
        match tokio::fs::remove_file(&completa).await {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(error_de_disco("borrar", &completa, &e)),
        }
    }
}

fn error_de_disco(que: &str, ruta: &Path, error: &std::io::Error) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("no se pudo {que} {}: {error}", ruta.display()))
}

fn nombre_al_azar() -> Result<String, ErrorPersistencia> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ErrorPersistencia::Otro("sin aleatoriedad".into()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[async_trait]
impl Almacen for Disco {
    async fn escribir(&self, empresa: IdEmpresa, contenido: &[u8]) -> Result<String, ErrorPersistencia> {
        let carpeta = self.carpeta.join(empresa.valor().to_string());
        tokio::fs::create_dir_all(&carpeta)
            .await
            .map_err(|e| error_de_disco("crear la carpeta", &carpeta, &e))?;
        let ruta = format!("{}/{}", empresa.valor(), nombre_al_azar()?);
        let completa = self.completa(&ruta)?;
        // Primero a un temporal y luego se renombra: nunca queda un archivo a medias con el nombre final.
        let temporal = completa.with_extension("parcial");
        tokio::fs::write(&temporal, contenido)
            .await
            .map_err(|e| error_de_disco("escribir", &temporal, &e))?;
        tokio::fs::rename(&temporal, &completa)
            .await
            .map_err(|e| error_de_disco("renombrar", &temporal, &e))?;
        Ok(ruta)
    }

    async fn leer(&self, ruta: &str) -> Result<Option<Vec<u8>>, ErrorPersistencia> {
        let completa = self.completa(ruta)?;
        match tokio::fs::read(&completa).await {
            Ok(contenido) => Ok(Some(contenido)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(error_de_disco("leer", &completa, &e)),
        }
    }

    async fn borrar(&self, ruta: &str) -> Result<(), ErrorPersistencia> {
        self.quitar(ruta).await.map(|_| ())
    }
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn carpeta_de_prueba(nombre: &str) -> PathBuf {
        let carpeta = std::env::temp_dir().join(format!(
            "notiasis-archivos-{nombre}-{}",
            nombre_al_azar().unwrap()
        ));
        std::fs::create_dir_all(&carpeta).unwrap();
        carpeta
    }

    #[tokio::test]
    async fn escribe_lee_y_borra_en_la_carpeta_de_la_empresa() {
        let carpeta = carpeta_de_prueba("disco");
        let disco = Disco::en(carpeta.clone());
        let ruta = disco.escribir(IdEmpresa::nuevo(7), b"%PDF-1.7").await.unwrap();
        assert!(ruta.starts_with("7/"));
        assert!(carpeta.join(&ruta).is_file());
        assert_eq!(
            disco.leer(&ruta).await.unwrap().as_deref(),
            Some(b"%PDF-1.7".as_slice())
        );
        disco.borrar(&ruta).await.unwrap();
        assert_eq!(disco.leer(&ruta).await.unwrap(), None);
        disco.borrar(&ruta).await.unwrap();
        std::fs::remove_dir_all(carpeta).unwrap();
    }

    #[tokio::test]
    async fn no_sale_de_la_carpeta() {
        let disco = Disco::en(carpeta_de_prueba("rutas"));
        for ruta in [
            "../7/0123456789abcdef0123456789abcdef",
            "7/../../etc/passwd",
            "/etc/passwd",
            "7/x",
            "7",
        ] {
            assert!(disco.leer(ruta).await.is_err(), "{ruta}");
        }
    }
}
