//! El `estado.json` que escribe el servicio `respaldo` (`registrar_estado` en `infra/respaldo/comun.sh`): el
//! último resultado de cada paso, con el fin de la última vez que salió bien.

use std::path::Path;

use jiff::Timestamp;
use serde::Deserialize;

/// Un archivo más grande no es el estado de los respaldos.
const TAMANO_MAXIMO: u64 = 64 * 1024;

/// El último resultado de un paso.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Paso {
    pub ok: bool,
    pub fin: Timestamp,
    /// El fin de la última vez que salió bien.
    pub ultimo_ok: Option<Timestamp>,
    pub error: Option<String>,
    /// El volcado (en el respaldo y en la prueba de restauración).
    pub archivo: Option<String>,
    pub bytes: Option<u64>,
    /// Las filas de todas las tablas.
    pub filas: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct EstadoRespaldos {
    pub respaldo: Option<Paso>,
    /// La prueba de restauración (semanal).
    pub prueba: Option<Paso>,
    /// La copia externa (solo si está configurada).
    pub remoto: Option<Paso>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LecturaRespaldos {
    /// No hay archivo: el servicio `respaldo` no ha terminado nada, o este proceso no ve su volumen.
    SinArchivo,
    Ilegible(String),
    Leido(Box<EstadoRespaldos>),
}

pub(crate) async fn leer(ruta: &Path) -> LecturaRespaldos {
    match tokio::fs::metadata(ruta).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return LecturaRespaldos::SinArchivo,
        Err(error) => return LecturaRespaldos::Ilegible(error.to_string()),
        Ok(datos) if datos.len() > TAMANO_MAXIMO => {
            return LecturaRespaldos::Ilegible(format!("el archivo pesa {} bytes", datos.len()));
        }
        Ok(_) => {}
    }
    match tokio::fs::read_to_string(ruta).await {
        Ok(texto) => desde_json(&texto),
        Err(error) => LecturaRespaldos::Ilegible(error.to_string()),
    }
}

pub(crate) fn desde_json(texto: &str) -> LecturaRespaldos {
    serde_json::from_str(texto).map_or_else(
        |error| LecturaRespaldos::Ilegible(format!("no es el estado de los respaldos: {error}")),
        |estado| LecturaRespaldos::Leido(Box::new(estado)),
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_lo_que_escribe_el_servicio_respaldo() {
        // Como lo deja `registrar_estado` (jq -S): con campos que aquí no se usan.
        let texto = r#"{
          "prueba": {"archivo": "notiasis-2026-12-06.dump", "error": null, "fin": "2026-12-06T08:01:10Z", "filas": 120,
                     "migracion": "20261206100000", "ok": true, "segundos": 9, "tablas": 70,
                     "ultimo_ok": "2026-12-06T08:01:10Z"},
          "remoto": {"error": "rclone: sin conexión", "fin": "2026-12-06T15:00:40Z", "ok": false,
                     "ultimo_ok": null},
          "respaldo": {"archivo": "notiasis-2026-12-06T1500.dump", "bytes": 52311, "comprobantes": 3,
                       "del_dia": null, "error": null, "fin": "2026-12-06T15:00:05Z", "filas": 120,
                       "migracion": "20261206100000", "ok": true, "segundos": 2, "tablas": 70,
                       "ultimo_ok": "2026-12-06T15:00:05Z"}
        }"#;
        let LecturaRespaldos::Leido(estado) = desde_json(texto) else {
            panic!("no se leyó: {:?}", desde_json(texto));
        };
        let respaldo = estado.respaldo.unwrap();
        assert!(respaldo.ok);
        assert_eq!(respaldo.bytes, Some(52_311));
        assert_eq!(respaldo.ultimo_ok, Some("2026-12-06T15:00:05Z".parse().unwrap()));
        let remoto = estado.remoto.unwrap();
        assert_eq!(
            (remoto.ok, remoto.ultimo_ok, remoto.error.as_deref()),
            (false, None, Some("rclone: sin conexión"))
        );
        assert!(estado.prueba.unwrap().ok);
    }

    #[test]
    fn otro_archivo_no_se_toma_por_el_estado() {
        assert!(matches!(desde_json("[]"), LecturaRespaldos::Ilegible(_)));
        assert!(matches!(
            desde_json(r#"{"respaldo": {"ok": "sí"}}"#),
            LecturaRespaldos::Ilegible(_)
        ));
        assert_eq!(desde_json("{}"), LecturaRespaldos::Leido(Box::default()));
    }

    #[tokio::test]
    async fn sin_archivo_no_es_un_error_de_lectura() {
        assert_eq!(
            leer(Path::new("/no-existe/estado.json")).await,
            LecturaRespaldos::SinArchivo
        );
    }
}
