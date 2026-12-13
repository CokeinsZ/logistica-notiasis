//! Especificación OpenAPI de toda la API: la de la raíz (salud) más la de cada módulo bajo
//! `/api/v1`. De ella se generan los tipos del frontend (`pnpm generar:api`).

use std::io::Write;
use std::process::ExitCode;

use archivos::ModuloArchivos;
use auditoria::ModuloAuditoria;
use axum::Json;
use clientes::ModuloClientes;
use configuracion::ModuloConfiguracion;
use cortes::ModuloCortes;
use dropi::ModuloDropi;
use empresas::ModuloEmpresas;
use envios::ModuloEnvios;
use gestion::ModuloGestion;
use identidad::ModuloIdentidad;
use notificaciones::ModuloNotificaciones;
use pedidos::ModuloPedidos;
use productos::ModuloProductos;
use reportes::ModuloReportes;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Logistica Notiasis · API",
        description = "API de la plataforma de confirmación y seguimiento de pedidos de Dropi. \
                       Los errores se responden como Problem Details (RFC 9457) con un `codigo` estable."
    ),
    paths(
        crate::salud::viva,
        crate::salud::lista,
        crate::operacion::http::salud_de_la_operacion,
        crate::operacion::http::operacion_de_la_plataforma,
        crate::exportacion::exportar_empresa
    ),
    tags(
        (name = "salud", description = "Estado del proceso"),
        (name = "operacion", description = "Respaldos, worker y empresas, para la superadministración (OPS-03)")
    )
)]
struct ApiRaiz;

/// La documentación de cada módulo (sus rutas son relativas a `/api/v1`). Un módulo nuevo con
/// rutas se agrega aquí y en `enrutador::construir`.
fn de_los_modulos() -> [(&'static str, utoipa::openapi::OpenApi); 14] {
    [
        ("envios", ModuloEnvios::documentacion()),
        ("productos", ModuloProductos::documentacion()),
        ("pedidos", ModuloPedidos::documentacion()),
        ("clientes", ModuloClientes::documentacion()),
        ("dropi", ModuloDropi::documentacion()),
        ("identidad", ModuloIdentidad::documentacion()),
        ("empresas", ModuloEmpresas::documentacion()),
        ("auditoria", ModuloAuditoria::documentacion()),
        ("configuracion", ModuloConfiguracion::documentacion()),
        ("notificaciones", ModuloNotificaciones::documentacion()),
        ("archivos", ModuloArchivos::documentacion()),
        ("gestion", ModuloGestion::documentacion()),
        ("reportes", ModuloReportes::documentacion()),
        ("cortes", ModuloCortes::documentacion()),
    ]
}

pub fn documento() -> utoipa::openapi::OpenApi {
    let mut documento = de_los_modulos()
        .into_iter()
        .fold(ApiRaiz::openapi(), |documento, (_, modulo)| {
            documento.nest("/api/v1", modulo)
        });
    env!("CARGO_PKG_VERSION").clone_into(&mut documento.info.version);
    documento
}

/// `GET /api/v1/openapi.json`.
pub(crate) async fn servir() -> Json<utoipa::openapi::OpenApi> {
    Json(documento())
}

/// `notiasis openapi`: imprime la especificación en la salida estándar.
pub(crate) fn imprimir() -> ExitCode {
    let resultado = documento()
        .to_pretty_json()
        .map_err(std::io::Error::other)
        .and_then(|json| writeln!(std::io::stdout(), "{json}"));
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("No se pudo generar la especificación OpenAPI: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod pruebas {
    use std::collections::BTreeMap;

    use super::*;

    /// Al combinar los documentos, un esquema con el mismo nombre en dos módulos (o en la raíz) pisa
    /// al otro (y el frontend recibe el tipo equivocado). Se puede repetir solo si es el mismo tipo
    /// (p. ej. `Rol`).
    #[test]
    fn ningun_esquema_distinto_se_repite_entre_modulos() {
        let mut vistos: BTreeMap<String, (&str, serde_json::Value)> = BTreeMap::new();
        let mut distintos = Vec::new();
        let documentos = std::iter::once(("raíz", ApiRaiz::openapi())).chain(de_los_modulos());
        for (modulo, documento) in &documentos.collect::<Vec<_>>() {
            for (nombre, esquema) in documento.components.iter().flat_map(|c| c.schemas.iter()) {
                let esquema = serde_json::to_value(esquema).unwrap();
                match vistos.get(nombre) {
                    Some((otro, anterior)) if *anterior != esquema => {
                        distintos.push(format!("{nombre} ({otro} y {modulo})"));
                    }
                    Some(_) => {}
                    None => {
                        vistos.insert(nombre.clone(), (modulo, esquema));
                    }
                }
            }
        }
        assert!(
            distintos.is_empty(),
            "esquemas distintos con el mismo nombre: {distintos:?}"
        );
    }

    /// utoipa usa el nombre del manejador como `operationId`, que debe ser único: con dos iguales, los
    /// tipos generados del frontend no compilan.
    #[test]
    fn cada_operacion_tiene_un_identificador_unico() {
        let json = serde_json::to_value(documento()).unwrap();
        let mut vistos: BTreeMap<String, String> = BTreeMap::new();
        let mut repetidos = Vec::new();
        for (ruta, item) in json["paths"].as_object().unwrap() {
            for (metodo, operacion) in item.as_object().unwrap() {
                let id = operacion["operationId"].as_str().unwrap_or_default().to_owned();
                let donde = format!("{metodo} {ruta}");
                if let Some(otra) = vistos.insert(id.clone(), donde.clone()) {
                    repetidos.push(format!("{id} ({otra} y {donde})"));
                }
            }
        }
        assert!(repetidos.is_empty(), "operationId repetidos: {repetidos:?}");
    }

    /// OpenAPI 3.1 exige la descripción de cada respuesta, y utoipa la omite si queda vacía.
    #[test]
    fn cada_respuesta_tiene_descripcion() {
        let json = serde_json::to_value(documento()).unwrap();
        let mut sin_descripcion = Vec::new();
        for (ruta, item) in json["paths"].as_object().unwrap() {
            for (metodo, operacion) in item.as_object().unwrap() {
                for (estado, respuesta) in operacion["responses"].as_object().unwrap() {
                    if respuesta["description"].as_str().is_none_or(str::is_empty) {
                        sin_descripcion.push(format!("{metodo} {ruta} {estado}"));
                    }
                }
            }
        }
        assert!(
            sin_descripcion.is_empty(),
            "respuestas sin descripción: {sin_descripcion:?}"
        );
    }
}
