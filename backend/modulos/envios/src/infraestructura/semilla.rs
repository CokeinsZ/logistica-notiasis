//! ENV-07: recomendaciones y oficinas de ejemplo para cada empresa nueva que las pida, con las
//! transportadoras que usan en la lista de la empresa. Son las del sistema actual, depuradas (sin
//! celulares ni repetidas, con el código DANE del municipio) y van dentro del binario
//! (`semilla/*.json`). La empresa las edita o las borra como cualquier otra.

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::dominio::Pais;

const RECOMENDACIONES: &str = include_str!("../../semilla/recomendaciones.json");
const OFICINAS: &str = include_str!("../../semilla/oficinas.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecomendacionDeEjemplo {
    ciudad: String,
    /// Código DANE, si la ciudad es un municipio (no un corregimiento como Bayunca).
    municipio: Option<String>,
    /// Nombre en el catálogo de transportadoras.
    transportadora: String,
    alterna: Option<String>,
    nota: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OficinaDeEjemplo {
    departamento: String,
    ciudad: String,
    /// Código DANE del municipio donde queda (Currulao → Turbo).
    municipio: Option<String>,
    direccion: String,
    transportadora: Option<String>,
    nota: Option<String>,
}

fn leer<T: DeserializeOwned>(json: &str, que: &str) -> Result<Vec<T>, ErrorPersistencia> {
    serde_json::from_str(json)
        .map_err(|e| ErrorPersistencia::Otro(format!("la semilla de {que} no se lee: {e}")))
}

/// Siembra los ejemplos en la empresa, dentro de la transacción que la crea. Las transportadoras se
/// reconocen por su nombre en el catálogo del país y el municipio por su código; las que usan quedan
/// en la lista de la empresa.
pub(crate) async fn sembrar(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    let pais = Pais::inicial();
    let recomendaciones: Vec<RecomendacionDeEjemplo> = leer(RECOMENDACIONES, "recomendaciones")?;
    let oficinas: Vec<OficinaDeEjemplo> = leer(OFICINAS, "oficinas")?;

    sqlx::query(
        "INSERT INTO envios.recomendacion (empresa_id, ciudad, municipio_id, transportadora_id, alterna_id, nota) \
         SELECT $1, s.ciudad, \
                (SELECT m.id FROM envios.municipio m JOIN envios.departamento d ON d.id = m.departamento_id \
                 WHERE d.pais = $2 AND m.codigo = s.municipio), \
                envios.resolver_transportadora($2, s.transportadora), \
                envios.resolver_transportadora($2, s.alterna), \
                s.nota \
         FROM unnest($3::text[], $4::text[], $5::text[], $6::text[], $7::text[]) \
              AS s(ciudad, municipio, transportadora, alterna, nota)",
    )
    .bind(empresa.valor())
    .bind(pais.codigo())
    .bind(recomendaciones.iter().map(|r| r.ciudad.as_str()).collect::<Vec<_>>())
    .bind(recomendaciones.iter().map(|r| r.municipio.as_deref()).collect::<Vec<_>>())
    .bind(recomendaciones.iter().map(|r| r.transportadora.as_str()).collect::<Vec<_>>())
    .bind(recomendaciones.iter().map(|r| r.alterna.as_deref()).collect::<Vec<_>>())
    .bind(recomendaciones.iter().map(|r| r.nota.as_deref()).collect::<Vec<_>>())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;

    sqlx::query(
        "INSERT INTO envios.oficina (empresa_id, departamento, ciudad, municipio_id, direccion, transportadora_id, nota) \
         SELECT $1, s.departamento, s.ciudad, \
                (SELECT m.id FROM envios.municipio m JOIN envios.departamento d ON d.id = m.departamento_id \
                 WHERE d.pais = $2 AND m.codigo = s.municipio), \
                s.direccion, envios.resolver_transportadora($2, s.transportadora), s.nota \
         FROM unnest($3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[]) \
              AS s(departamento, ciudad, municipio, direccion, transportadora, nota)",
    )
    .bind(empresa.valor())
    .bind(pais.codigo())
    .bind(oficinas.iter().map(|o| o.departamento.as_str()).collect::<Vec<_>>())
    .bind(oficinas.iter().map(|o| o.ciudad.as_str()).collect::<Vec<_>>())
    .bind(oficinas.iter().map(|o| o.municipio.as_deref()).collect::<Vec<_>>())
    .bind(oficinas.iter().map(|o| o.direccion.as_str()).collect::<Vec<_>>())
    .bind(oficinas.iter().map(|o| o.transportadora.as_deref()).collect::<Vec<_>>())
    .bind(oficinas.iter().map(|o| o.nota.as_deref()).collect::<Vec<_>>())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;

    sqlx::query(
        "INSERT INTO envios.transportadora_de_empresa (empresa_id, transportadora_id) \
         SELECT $1, transportadora_id FROM envios.recomendacion WHERE empresa_id = $1 \
         UNION SELECT $1, alterna_id FROM envios.recomendacion WHERE empresa_id = $1 AND alterna_id IS NOT NULL \
         UNION SELECT $1, transportadora_id FROM envios.oficina WHERE empresa_id = $1 AND transportadora_id IS NOT NULL \
         ON CONFLICT DO NOTHING",
    )
    .bind(empresa.valor())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// La calidad de la semilla: que una persona pudiera haber escrito cada fila y que la depuración no se
/// pierda al editarla. Que la base la acepte completa lo prueba `crates/app/tests/envios.rs`.
#[cfg(test)]
mod pruebas {
    use std::collections::HashSet;

    use super::*;
    use crate::dominio::{DatosOficina, DatosRecomendacion};
    use crate::pruebas::normalizar;

    /// Las transportadoras de Colombia que crean las migraciones.
    const CATALOGO: [&str; 7] = [
        "TCC",
        "Envía",
        "Coordinadora",
        "Interrapidísimo",
        "Veloces",
        "Derocha Express",
        "Wiilog",
    ];

    fn recomendaciones() -> Vec<RecomendacionDeEjemplo> {
        leer(RECOMENDACIONES, "recomendaciones").unwrap()
    }

    fn oficinas() -> Vec<OficinaDeEjemplo> {
        leer(OFICINAS, "oficinas").unwrap()
    }

    /// Diez cifras seguidas (aunque vayan separadas por espacios, puntos o guiones): un celular o un
    /// fijo con indicativo.
    fn tiene_telefono(texto: &str) -> bool {
        let mut cifras = 0;
        for c in texto.chars() {
            if c.is_ascii_digit() {
                cifras += 1;
                if cifras >= 10 {
                    return true;
                }
            } else if !matches!(c, ' ' | '.' | '-') {
                cifras = 0;
            }
        }
        false
    }

    fn es_codigo_dane(codigo: &str) -> bool {
        codigo.len() == 5 && codigo.bytes().all(|b| b.is_ascii_digit())
    }

    #[test]
    fn el_detector_de_telefonos_distingue_una_direccion() {
        assert!(tiene_telefono("Llamar al 310 555 1234"));
        assert!(tiene_telefono("Tel. 601-555-1234"));
        assert!(!tiene_telefono(
            "RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87"
        ));
        assert!(!tiene_telefono("CL 99 NO 100 33 LOCAL 2"));
    }

    #[test]
    fn cada_recomendacion_es_valida_como_si_la_escribiera_una_persona() {
        let lista = recomendaciones();
        assert!(!lista.is_empty());
        for r in &lista {
            let alterna = r.alterna.as_ref().map(|_| 2);
            let datos = DatosRecomendacion::nuevos(&r.ciudad, Some(1), alterna, r.nota.as_deref(), &[]);
            assert!(datos.is_ok(), "{r:?}: {datos:?}");
            assert_ne!(r.alterna.as_ref(), Some(&r.transportadora), "{r:?}");
        }
    }

    #[test]
    fn cada_oficina_es_valida_como_si_la_escribiera_una_persona() {
        let lista = oficinas();
        assert!(!lista.is_empty());
        for o in &lista {
            let datos = DatosOficina::nuevos(
                Some(&o.departamento),
                &o.ciudad,
                &o.direccion,
                Some(1),
                o.nota.as_deref(),
                true,
            );
            assert!(datos.is_ok(), "{o:?}: {datos:?}");
        }
    }

    #[test]
    fn las_transportadoras_son_las_del_catalogo() {
        let elegidas = recomendaciones()
            .into_iter()
            .flat_map(|r| [Some(r.transportadora), r.alterna])
            .chain(oficinas().into_iter().map(|o| o.transportadora))
            .flatten();
        for nombre in elegidas {
            assert!(
                CATALOGO.contains(&nombre.as_str()),
                "«{nombre}» no está en el catálogo"
            );
        }
    }

    #[test]
    fn los_municipios_son_codigos_dane() {
        let codigos = recomendaciones()
            .into_iter()
            .filter_map(|r| r.municipio)
            .chain(oficinas().into_iter().filter_map(|o| o.municipio));
        for codigo in codigos {
            assert!(es_codigo_dane(&codigo), "«{codigo}» no es un código DANE");
        }
        // Las oficinas siempre tienen municipio: quedan en uno aunque la ciudad sea un corregimiento.
        assert!(oficinas().iter().all(|o| o.municipio.is_some()));
    }

    #[test]
    fn no_hay_repetidas() {
        let mut ciudades = HashSet::new();
        let mut municipios = HashSet::new();
        for r in recomendaciones() {
            assert!(
                ciudades.insert(normalizar(&r.ciudad)),
                "ciudad repetida: {}",
                r.ciudad
            );
            if let Some(m) = r.municipio {
                assert!(municipios.insert(m.clone()), "municipio repetido: {m}");
            }
        }
        let mut direcciones = HashSet::new();
        for o in oficinas() {
            let llave = (
                normalizar(&o.departamento),
                normalizar(&o.ciudad),
                normalizar(&o.direccion),
            );
            assert!(direcciones.insert(llave), "oficina repetida: {o:?}");
        }
    }

    #[test]
    fn no_hay_telefonos() {
        for r in recomendaciones() {
            assert!(!r.nota.as_deref().is_some_and(tiene_telefono), "{r:?}");
        }
        for o in oficinas() {
            assert!(!tiene_telefono(&o.direccion), "{o:?}");
            assert!(!o.nota.as_deref().is_some_and(tiene_telefono), "{o:?}");
        }
    }
}
