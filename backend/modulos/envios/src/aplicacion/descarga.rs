//! ENV-11 · Las transportadoras por ciudad y producto y las oficinas de la empresa, en un Excel de dos hojas
//! («Transportadoras» y «Oficinas») para descargar.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use nucleo::ErrorPersistencia;

use super::puertos::{Oficina, ProductoResumen, Recomendacion, TransportadoraResumen};
use super::{CasosDeUso, ErrorEnvios, MODULO};
use plataforma::libro::{self, Celda, Hoja};

/// El nombre del archivo que se descarga.
pub(crate) const NOMBRE_DEL_LIBRO: &str = "transportadoras-y-oficinas.xlsx";

/// Un archivo para descargar: su nombre y su contenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Descarga {
    pub(crate) nombre: &'static str,
    pub(crate) contenido: Vec<u8>,
}

fn nombre(t: Option<&TransportadoraResumen>) -> Celda {
    Celda::texto(t.map(|t| t.nombre.clone()).unwrap_or_default())
}

fn producto(p: &ProductoResumen) -> String {
    if p.activo {
        p.nombre.clone()
    } else {
        format!("{} (desactivado)", p.nombre)
    }
}

/// Una fila por ciudad, con la transportadora de todos sus productos («Todos») o de los que no van con otra («Los
/// demás»; «Ninguna» si la ciudad solo tiene la de algunos productos); debajo, una por cada producto que va con otra
/// allí, por nombre.
pub(crate) fn hoja_de_transportadoras(recomendaciones: &[Recomendacion]) -> Hoja<'static> {
    let mut filas = Vec::new();
    for r in recomendaciones {
        let departamento = r
            .municipio
            .as_ref()
            .map(|m| m.departamento.clone())
            .unwrap_or_default();
        let fila = |producto: String, t: Celda, alterna, nota: &Option<String>| {
            vec![
                Celda::texto(r.ciudad.clone()),
                Celda::texto(departamento.clone()),
                Celda::texto(producto),
                t,
                nombre(alterna),
                Celda::texto(nota.clone().unwrap_or_default()),
            ]
        };
        let todos = if r.por_producto.is_empty() {
            "Todos"
        } else {
            "Los demás"
        };
        let de_la_ciudad = match &r.transportadora {
            Some(t) => nombre(Some(t)),
            None => Celda::texto("Ninguna"),
        };
        filas.push(fila(todos.into(), de_la_ciudad, r.alterna.as_ref(), &r.nota));
        let mut por_producto: Vec<(String, Vec<Celda>)> = r
            .por_producto
            .iter()
            .flat_map(|g| {
                g.productos.iter().map(move |p| {
                    (
                        p.nombre.to_lowercase(),
                        fila(
                            producto(p),
                            nombre(Some(&g.transportadora)),
                            g.alterna.as_ref(),
                            &g.nota,
                        ),
                    )
                })
            })
            .collect();
        por_producto.sort_by(|a, b| a.0.cmp(&b.0));
        filas.extend(por_producto.into_iter().map(|(_, f)| f));
    }
    Hoja {
        nombre: "Transportadoras",
        encabezados: vec![
            "Ciudad",
            "Departamento",
            "Producto",
            "Transportadora",
            "Alterna",
            "Nota",
        ],
        filas,
    }
}

/// Una fila por oficina, en el orden de la lista (por lugar y, en cada ciudad, primero las más usadas). Con
/// `con_apagadas`, también las apagadas, con la columna «Activa».
pub(crate) fn hoja_de_oficinas(oficinas: &[Oficina], con_apagadas: bool) -> Hoja<'static> {
    let mut encabezados = vec![
        "Departamento",
        "Ciudad",
        "Dirección",
        "Transportadora",
        "Nota",
        "Usos",
    ];
    if con_apagadas {
        encabezados.push("Activa");
    }
    let filas = oficinas
        .iter()
        .map(|o| {
            let mut fila = vec![
                Celda::texto(o.departamento.clone()),
                Celda::texto(o.ciudad.clone()),
                Celda::texto(o.direccion.clone()),
                nombre(o.transportadora.as_ref()),
                Celda::texto(o.nota.clone().unwrap_or_default()),
                Celda::Entero(i64::from(o.usos)),
            ];
            if con_apagadas {
                fila.push(Celda::texto(if o.activa { "Sí" } else { "No" }));
            }
            fila
        })
        .collect();
    Hoja {
        nombre: "Oficinas",
        encabezados,
        filas,
    }
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-11 · Las transportadoras por ciudad y producto y las oficinas de la empresa, en un Excel de dos hojas. Pide
    /// `exportar` («Descargar listas»); las oficinas apagadas van solo para quien edita envíos. Queda en la auditoría.
    pub(crate) async fn descargar(
        &self,
        actor: &ActorDeEmpresa,
        ip: IpAddr,
    ) -> Result<Descarga, ErrorEnvios> {
        if !actor.puede(Permiso::Exportar) {
            return Err(ErrorEnvios::SinPermisoParaDescargar);
        }
        let con_apagadas = actor.puede(Permiso::EditarEnvios);
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let recomendaciones = self.empresas.recomendaciones(&mut c, actor.empresa).await?;
        let oficinas = self
            .empresas
            .oficinas(&mut c, actor.empresa, con_apagadas)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "envios.descargados", "empresa", actor.empresa)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(serde_json::json!({
                "ciudades": recomendaciones.len(),
                "oficinas": oficinas.len(),
                "con_apagadas": con_apagadas,
            }));
        self.auditar(&mut c, entrada).await?;
        self.transacciones.confirmar(c).await?;
        let hojas = [
            hoja_de_transportadoras(&recomendaciones),
            hoja_de_oficinas(&oficinas, con_apagadas),
        ];
        let contenido = libro::xlsx(&hojas).map_err(|e| {
            ErrorEnvios::Persistencia(ErrorPersistencia::Otro(format!(
                "no se pudo escribir el Excel: {e}"
            )))
        })?;
        Ok(Descarga {
            nombre: NOMBRE_DEL_LIBRO,
            contenido,
        })
    }
}
