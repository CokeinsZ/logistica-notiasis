//! [`OtrosModulos`] con las API de `configuracion`, `pedidos`, `productos`, `clientes`, `notificaciones` y
//! `envios`, en la misma transacción: este módulo no lee sus tablas.

use std::collections::HashMap;

use async_trait::async_trait;
use jiff::civil::Date;
use nucleo::{ErrorPersistencia, IdEmpresa};
use pedidos::api::PedidoParaGestion;
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::ficha::contexto_de;
use crate::aplicacion::puertos::{
    Ajustes, CambioDeEstado, OficinaSugerida, OtrosModulos, ProductoDelPedido, Salida,
};
use crate::dominio::alertas::{MarcaDelCliente, PedidoDelCliente, ReglasDeAlertas};
use crate::dominio::asignacion::Cuenta;
use crate::dominio::recomendada::{RecomendacionDeLaCiudad, Recomendada, TransportadoraRecomendada};
use crate::dominio::seguimiento::Proceso;
use crate::dominio::whatsapp::{Plantilla, Transportadora};
use crate::dominio::{Linea, Pedido};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct OtrosModulosPg;

fn transportadora_recomendada(t: envios::api::TransportadoraConNombre) -> TransportadoraRecomendada {
    TransportadoraRecomendada {
        id: t.id,
        nombre: t.nombre,
    }
}

fn recomendada(
    transportadora: envios::api::TransportadoraConNombre,
    alterna: Option<envios::api::TransportadoraConNombre>,
    nota: Option<String>,
) -> Recomendada {
    Recomendada {
        transportadora: transportadora_recomendada(transportadora),
        alterna: alterna.map(transportadora_recomendada),
        nota,
    }
}

fn pedido(p: PedidoParaGestion) -> Pedido {
    Pedido {
        id: p.id,
        fuente: p.fuente,
        id_externo: p.id_externo,
        creado_en: p.creado_en,
        fecha_creacion: p.fecha_creacion,
        estado: p.estado,
        estado_externo_id: p.estado_externo_id,
        grupo: p.grupo,
        retirado: p.retirado,
        cliente_id: p.cliente_id,
        nombre_cliente: p.nombre_cliente,
        telefono: p.telefono,
        departamento: p.departamento,
        ciudad: p.ciudad,
        municipio_id: p.municipio_id,
        direccion: p.direccion,
        transportadora: p.transportadora,
        transportadora_id: p.transportadora_id,
        guia: p.guia,
        moneda: p.moneda,
        total: p.total,
        tienda: p.tienda,
        notas_origen: p.notas_origen,
        novedad: p.novedad,
        lineas: p
            .lineas
            .into_iter()
            .map(|l| Linea {
                producto: l.producto,
                nombre: l.nombre,
                cantidad: l.cantidad,
            })
            .collect(),
    }
}

#[async_trait]
impl OtrosModulos<UnidadDeTrabajo> for OtrosModulosPg {
    async fn ajustes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Ajustes, ErrorPersistencia> {
        let a = configuracion::api::para_gestion(c, empresa).await?;
        Ok(Ajustes {
            zona: a.zona,
            horario_dia_inicio: a.horario_dia_inicio,
            monto_anticipo: a.monto_anticipo,
            minutos_espera_reflejo: a.minutos_espera_reflejo,
            alerta_precio: a.alerta_precio,
            alertas: ReglasDeAlertas {
                direccion: a.alerta_direccion,
                otro_pedido: a.alerta_otro_pedido,
                historial: a.alerta_historial_cliente,
                cantidad: a.alerta_cantidad.then_some(u32::from(a.cantidad_inusual)),
            },
        })
    }

    async fn pendientes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Pedido>, ErrorPersistencia> {
        Ok(pedidos::api::pendientes(c, empresa)
            .await?
            .into_iter()
            .map(pedido)
            .collect())
    }

    async fn pedidos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<Vec<Pedido>, ErrorPersistencia> {
        Ok(pedidos::api::para_gestion(c, empresa, ids)
            .await?
            .into_iter()
            .map(pedido)
            .collect())
    }

    async fn pedido_para_gestionar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Pedido>, ErrorPersistencia> {
        Ok(pedidos::api::para_gestionar(c, empresa, id).await?.map(pedido))
    }

    async fn historial(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Vec<CambioDeEstado>, ErrorPersistencia> {
        Ok(pedidos::api::historial(c, empresa, id)
            .await?
            .into_iter()
            .map(|h| CambioDeEstado {
                historial: h.historial,
                estado_externo_id: h.estado_externo_id,
                estado: h.estado,
                grupo: h.grupo,
                grupo_anterior: h.grupo_anterior,
                ocurrido_en: h.ocurrido_en,
            })
            .collect())
    }

    async fn ultima_salida(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Salida>, ErrorPersistencia> {
        Ok(pedidos::api::ultima_salida_de_pendiente(c, empresa, id)
            .await?
            .map(|s| Salida {
                historial: s.historial,
                pedido: s.pedido,
                grupo: s.grupo,
                ocurrido_en: s.ocurrido_en,
            }))
    }

    async fn precios(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        consultas: &[(i64, u32, Date)],
    ) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
        productos::api::precios_en(c, empresa, consultas).await
    }

    async fn productos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ids: &[i64],
        hoy: Date,
    ) -> Result<Vec<ProductoDelPedido>, ErrorPersistencia> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(productos::api::fichas(c, empresa, ids, hoy)
            .await?
            .into_iter()
            .map(|f| ProductoDelPedido {
                id: f.id,
                nombre: f.nombre,
                especificaciones: f.especificaciones,
                activo: f.activo,
                proveedor: f.proveedor,
                ciudad_bodega: f.ciudad_bodega,
                precios: f.precios,
            })
            .collect())
    }

    async fn celular(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cliente: i64,
    ) -> Result<Option<String>, ErrorPersistencia> {
        Ok(clientes::api::celulares(c, empresa, &[cliente])
            .await?
            .remove(&cliente)
            .map(|t| t.como_texto().to_owned()))
    }

    async fn plantillas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        proceso: Option<Proceso>,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia> {
        Ok(
            notificaciones::api::plantillas_activas(c, empresa, contexto_de(proceso))
                .await?
                .into_iter()
                .map(|p| Plantilla {
                    id: p.id,
                    nombre: p.nombre,
                    para_aviso: p.para_aviso,
                    con_anticipo: p.con_anticipo,
                    productos: p.productos,
                    mensaje: p.mensaje,
                    datos: p.datos,
                })
                .collect(),
        )
    }

    async fn en_seguimiento(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<(Pedido, jiff::Timestamp)>, ErrorPersistencia> {
        Ok(pedidos::api::en_seguimiento(c, empresa)
            .await?
            .into_iter()
            .map(|p| (pedido(p.pedido), p.desde))
            .collect())
    }

    async fn oficinas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        p: &Pedido,
    ) -> Result<Vec<OficinaSugerida>, ErrorPersistencia> {
        let lugar = envios::api::LugarDelPedido {
            municipio: p.municipio_id,
            departamento: &p.departamento,
            ciudad: &p.ciudad,
            transportadora: p.transportadora_id,
        };
        Ok(envios::api::oficinas_de_la_ciudad(c, empresa, lugar)
            .await?
            .into_iter()
            .map(|o| OficinaSugerida {
                del_pedido: p.transportadora_id.is_some() && o.transportadora_id == p.transportadora_id,
                id: o.id,
                direccion: o.direccion,
                ciudad: o.ciudad,
                departamento: o.departamento,
                transportadora: o.transportadora,
                nota: o.nota,
            })
            .collect())
    }

    async fn recomendacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        p: &Pedido,
    ) -> Result<Option<RecomendacionDeLaCiudad>, ErrorPersistencia> {
        let lugar = envios::api::LugarDelPedido {
            municipio: p.municipio_id,
            departamento: &p.departamento,
            ciudad: &p.ciudad,
            transportadora: p.transportadora_id,
        };
        let mut productos: Vec<i64> = Vec::new();
        for producto in p.lineas.iter().filter_map(|l| l.producto) {
            if !productos.contains(&producto) {
                productos.push(producto);
            }
        }
        Ok(
            envios::api::recomendacion_del_pedido(c, empresa, lugar, &productos)
                .await?
                .map(|r| RecomendacionDeLaCiudad {
                    ciudad: r.ciudad,
                    de_la_ciudad: r.transportadora.map(|t| recomendada(t, r.alterna, r.nota)),
                    por_producto: r
                        .por_producto
                        .into_iter()
                        .map(|g| (g.productos, recomendada(g.transportadora, g.alterna, g.nota)))
                        .collect(),
                }),
        )
    }

    async fn transportadora(
        &self,
        c: &mut UnidadDeTrabajo,
        id: i16,
    ) -> Result<Option<Transportadora>, ErrorPersistencia> {
        Ok(envios::api::transportadora(c, id).await?.map(|t| Transportadora {
            nombre: t.nombre,
            url_rastreo: t.url_rastreo,
        }))
    }

    async fn cuentas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        Ok(pedidos::api::fuentes(c, empresa)
            .await?
            .into_iter()
            .map(|f| Cuenta {
                id: f.id,
                nombre: f.nombre,
                pais: f.pais,
            })
            .collect())
    }

    async fn de_la_cuenta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cuenta: i64,
        ids: &[i64],
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        pedidos::api::de_la_fuente(c, empresa, cuenta, ids).await
    }

    async fn pedidos_de_clientes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<PedidoDelCliente>, ErrorPersistencia> {
        Ok(pedidos::api::de_los_clientes(c, empresa, clientes)
            .await?
            .into_iter()
            .map(|p| PedidoDelCliente {
                cliente: p.cliente_id,
                id: p.id,
                id_externo: p.id_externo,
                grupo: p.grupo,
            })
            .collect())
    }

    async fn marcas_de_clientes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<HashMap<i64, Vec<MarcaDelCliente>>, ErrorPersistencia> {
        Ok(clientes::api::marcas_vigentes(c, empresa, clientes)
            .await?
            .into_iter()
            .map(|(cliente, marcas)| {
                let marcas = marcas
                    .into_iter()
                    .map(|m| MarcaDelCliente {
                        tipo: m.tipo.clave(),
                        motivo: m.motivo,
                    })
                    .collect();
                (cliente, marcas)
            })
            .collect())
    }
}
