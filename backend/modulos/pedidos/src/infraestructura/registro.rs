//! Registro de lo que trae la sincronización, por lotes (una página de Dropi, hasta 100 pedidos, en pocas
//! consultas). Lo usa `dropi` desde `api.rs`, dentro de su transacción con el alcance de la empresa.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use notificaciones::api::{Evento, Eventos, EventosPg};
use nucleo::{ErrorPersistencia, IdEmpresa, Telefono};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use serde::Serialize;

use crate::api::{AlCambiarEstado, Fuente, PedidoRecibido, Registro, Retiro, SalidaDePendiente};
use crate::dominio::Grupo;
use crate::dominio::lineas::{Linea, resumir};
use crate::dominio::momentos::Momentos;
use crate::dominio::novedades::{self as reglas, Entrada, texto_de_novedad};
use crate::dominio::retiro::se_puede_retirar;
use crate::infraestructura::novedades::{self, Observacion};
use crate::infraestructura::{dinero, momentos, retencion};

/// Tema de los cambios en vivo: las pantallas de pedidos de la empresa recargan.
pub(crate) const TEMA: &str = "pedidos";

/// Cómo se guarda un estado que llega vacío.
const SIN_ESTADO: &str = "(sin estado)";

/// Los textos se cortan al largo de su columna.
fn cortar(texto: &str, largo: usize) -> String {
    texto.trim().chars().take(largo).collect()
}

fn cortar_opcional(texto: Option<&str>, largo: usize) -> Option<String> {
    texto.map(|t| cortar(t, largo)).filter(|t| !t.is_empty())
}

fn nombre_de_estado(estado: &str) -> String {
    match estado.trim() {
        "" => SIN_ESTADO.into(),
        e => cortar(e, 120),
    }
}

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

/// Un pedido listo para `jsonb_to_recordset` (las fechas viajan como texto ISO 8601).
#[derive(Serialize)]
struct FilaPedido {
    id_externo: i64,
    creado_en: Timestamp,
    actualizado_en: Option<Timestamp>,
    fecha_creacion: Date,
    estado_id: i64,
    cliente_id: Option<i64>,
    nombre_cliente: String,
    telefono: String,
    departamento: String,
    ciudad: String,
    municipio_id: Option<i32>,
    direccion: String,
    transportadora: String,
    transportadora_id: Option<i16>,
    guia: Option<String>,
    moneda: String,
    total: i64,
    flete: i64,
    tienda: Option<String>,
    notas_origen: Option<String>,
    novedad: Option<String>,
    con_recaudo: Option<bool>,
    resumen_productos: String,
    unidades: u32,
}

#[derive(Serialize)]
struct FilaLinea {
    pedido_id: i64,
    posicion: usize,
    producto_id_externo: Option<i64>,
    nombre_producto: String,
    cantidad: u32,
    producto_id: Option<i64>,
    costo: Option<i64>,
    costo_del_pedido: bool,
}

#[derive(Debug, Serialize)]
struct FilaHistorial {
    pedido_id: i64,
    estado_id: i64,
    grupo: &'static str,
    grupo_anterior: Option<&'static str>,
    ocurrido_en: Timestamp,
    fecha: Date,
}

#[derive(sqlx::FromRow)]
struct Guardado {
    id: i64,
    id_externo: i64,
    nuevo: bool,
    grupo: String,
    estado_externo_id: i64,
}

pub(crate) async fn registrar(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pedidos: &[PedidoRecibido],
    ahora: Timestamp,
    al_cambiar: &dyn AlCambiarEstado,
) -> Result<Registro, ErrorPersistencia> {
    let empresa = fuente.empresa;
    let pedidos = a_registrar(c, fuente, pedidos).await?;
    if pedidos.is_empty() {
        return Ok(Registro::default());
    }
    let pais = pais_de_la_fuente(c, fuente).await?;
    let (estados, estados_nuevos) = registrar_estados(c, empresa, &pais, &pedidos).await?;
    let filas = filas_de_pedidos(c, fuente, &pais, &pedidos, &estados).await?;
    let previos = bloquear_los_que_estaban(c, fuente, &pedidos).await?;

    let guardados = guardar_pedidos(c, fuente, &filas).await?;
    let por_numero: HashMap<i64, &PedidoRecibido> = pedidos.iter().map(|p| (p.id_externo, *p)).collect();
    if !guardados.is_empty() {
        guardar_lineas(c, empresa, &pais, &guardados, &por_numero).await?;
    }
    // DIN-01 y DIN-03 · El costo que les falta a las líneas y lo que llegó con los pedidos completos se guardan aunque
    // el pedido no haya cambiado.
    let reescritos: HashSet<i64> = guardados.iter().map(|g| g.id_externo).collect();
    let con_dinero = dinero::guardar_dinero(c, empresa, fuente.id, &pedidos, &reescritos, ahora).await?;
    // NOV-01 y LOG-02 · Las novedades y los momentos exactos de los pedidos completos, aunque el pedido no haya cambiado.
    guardar_lo_del_historial(c, fuente, &pedidos, &estados).await?;
    if guardados.is_empty() {
        return Ok(Registro {
            estados_nuevos,
            dinero_sin_avisar: con_dinero,
            ..Registro::default()
        });
    }

    let cambios = Cambios::de(&guardados, &por_numero, &previos, &fuente.zona, ahora)?;
    let salidas = guardar_historial(c, empresa, &cambios.historial).await?;
    novedades::guardar_observadas(c, empresa, &cambios.observaciones).await?;
    if !salidas.is_empty() {
        al_cambiar.salieron_de_pendiente(c, empresa, &salidas).await?;
    }
    avisar(c, empresa).await?;
    Ok(Registro {
        estados_nuevos,
        ..cambios.registro
    })
}

/// Los pedidos de la página que se registran: un pedido repetido (las páginas se solapan) una vez, el último; y sin
/// los de días que ya se borraron (retención de 3 meses): un pedido viejo que cambia de estado en el origen se ignora.
async fn a_registrar<'a>(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pedidos: &'a [PedidoRecibido],
) -> Result<Vec<&'a PedidoRecibido>, ErrorPersistencia> {
    let mut vistos = HashSet::new();
    let mut unicos: Vec<&PedidoRecibido> = pedidos
        .iter()
        .rev()
        .filter(|p| vistos.insert(p.id_externo))
        .collect();
    unicos.reverse();
    if let Some(hasta) = retencion::borrados_hasta_para_registrar(c, fuente.empresa).await? {
        unicos.retain(|p| fuente.zona.to_datetime(p.creado_en).date() > hasta);
    }
    Ok(unicos)
}

/// Cada pedido como se guarda: con su estado, su cliente (por su celular, CLI-01), su municipio y su transportadora
/// (los de `envios`), el resumen de sus productos y los textos cortados a su largo.
async fn filas_de_pedidos(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pais: &str,
    pedidos: &[&PedidoRecibido],
    estados: &HashMap<String, (i64, Grupo)>,
) -> Result<Vec<FilaPedido>, ErrorPersistencia> {
    let empresa = fuente.empresa;
    let celulares: Vec<(Telefono, String)> = pedidos
        .iter()
        .filter_map(|p| p.celular.clone().map(|t| (t, p.nombre_cliente.clone())))
        .collect();
    let clientes = clientes::api::identificar(c, empresa, &celulares).await?;
    let lugares: Vec<(&str, &str)> = pedidos
        .iter()
        .map(|p| (p.departamento.trim(), p.ciudad.trim()))
        .collect();
    let municipios = envios::api::resolver_municipios(c, pais, &lugares).await?;
    let nombres: Vec<&str> = pedidos.iter().map(|p| p.transportadora.trim()).collect();
    let transportadoras = envios::api::resolver_transportadoras(c, pais, &nombres).await?;

    let mut filas = Vec::with_capacity(pedidos.len());
    for (i, p) in pedidos.iter().enumerate() {
        let (estado_id, _) = *estados
            .get(&nombre_de_estado(&p.estado))
            .ok_or_else(|| corrupto("estado sin registrar"))?;
        let lineas: Vec<Linea<'_>> = p
            .lineas
            .iter()
            .map(|l| Linea {
                nombre: &l.nombre,
                cantidad: l.cantidad,
            })
            .collect();
        let (resumen_productos, unidades) = resumir(&lineas);
        filas.push(FilaPedido {
            id_externo: p.id_externo,
            creado_en: p.creado_en,
            actualizado_en: p.actualizado_en,
            fecha_creacion: fuente.zona.to_datetime(p.creado_en).date(),
            estado_id,
            cliente_id: p.celular.as_ref().and_then(|t| clientes.get(t).copied()),
            nombre_cliente: cortar(&p.nombre_cliente, 200),
            telefono: cortar(&p.telefono, 40),
            departamento: cortar(&p.departamento, 80),
            ciudad: cortar(&p.ciudad, 120),
            municipio_id: municipios.get(i).copied().flatten(),
            direccion: cortar(&p.direccion, 500),
            transportadora: cortar(&p.transportadora, 80),
            transportadora_id: transportadoras.get(i).copied().flatten(),
            guia: cortar_opcional(p.guia.as_deref(), 80),
            moneda: fuente.moneda.clone(),
            total: p.total.max(0),
            flete: p.flete.max(0),
            tienda: cortar_opcional(p.tienda.as_deref(), 120),
            notas_origen: cortar_opcional(p.notas.as_deref(), 1000),
            novedad: cortar_opcional(p.novedad.as_deref(), 300),
            con_recaudo: p.con_recaudo,
            resumen_productos,
            unidades,
        });
    }
    Ok(filas)
}

/// Los que ya estaban, con su grupo, bloqueados hasta el final: si otra sincronización (un pedido que alguien pidió
/// actualizar) registra el mismo pedido, espera y ve el grupo nuevo.
async fn bloquear_los_que_estaban(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pedidos: &[&PedidoRecibido],
) -> Result<HashMap<i64, Grupo>, ErrorPersistencia> {
    let ids: Vec<i64> = pedidos.iter().map(|p| p.id_externo).collect();
    let filas: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id_externo, grupo::text FROM pedidos.pedido \
         WHERE empresa_id = $1 AND fuente_id = $2 AND id_externo = ANY($3) FOR UPDATE",
    )
    .bind(fuente.empresa.valor())
    .bind(fuente.id)
    .bind(&ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    filas
        .into_iter()
        .map(|(id, grupo)| Ok((id, Grupo::desde_clave(&grupo).ok_or_else(|| corrupto("grupo"))?)))
        .collect()
}

/// Lo que dejan los pedidos que cambiaron en la página: cuántos nuevos, actualizados y cambios de grupo, las filas del
/// historial (PED-05) y lo que se ve de sus novedades (NOV-01). Sin base de datos.
#[derive(Debug, Default)]
struct Cambios {
    registro: Registro,
    historial: Vec<FilaHistorial>,
    observaciones: Vec<Observacion>,
}

impl Cambios {
    fn de(
        guardados: &[Guardado],
        por_numero: &HashMap<i64, &PedidoRecibido>,
        previos: &HashMap<i64, Grupo>,
        zona: &jiff::tz::TimeZone,
        ahora: Timestamp,
    ) -> Result<Self, ErrorPersistencia> {
        let mut cambios = Self::default();
        for g in guardados {
            let p = por_numero
                .get(&g.id_externo)
                .ok_or_else(|| corrupto("pedido guardado que no llegó"))?;
            let grupo = Grupo::desde_clave(&g.grupo).ok_or_else(|| corrupto("grupo"))?;
            let anterior = previos.get(&g.id_externo).copied();
            // El pedido completo ya dejó sus novedades exactas.
            if p.historial.is_none() {
                cambios
                    .observaciones
                    .push(observacion(g, p, grupo, anterior, ahora));
            }
            if g.nuevo {
                cambios.registro.nuevos += 1;
            } else {
                cambios.registro.actualizados += 1;
            }
            if let Some(ocurrido_en) = cambio_de_grupo(g, p, grupo, anterior, ahora) {
                if !g.nuevo {
                    cambios.registro.cambios_de_grupo += 1;
                }
                cambios.historial.push(FilaHistorial {
                    pedido_id: g.id,
                    estado_id: g.estado_externo_id,
                    grupo: grupo.clave(),
                    grupo_anterior: if g.nuevo { None } else { anterior.map(Grupo::clave) },
                    ocurrido_en,
                    fecha: zona.to_datetime(ocurrido_en).date(),
                });
            }
        }
        Ok(cambios)
    }
}

/// PED-05 · Cuándo llegó el pedido a su grupo, si deja una fila en el historial: un pedido nuevo está en su grupo desde
/// que llegó a él (si es pendiente, desde que se creó); uno que ya estaba, solo si cambió de grupo. `None` si no cambió
/// o si otra sincronización lo creó mientras tanto (ya dejó su fila).
fn cambio_de_grupo(
    g: &Guardado,
    p: &PedidoRecibido,
    grupo: Grupo,
    anterior: Option<Grupo>,
    ahora: Timestamp,
) -> Option<Timestamp> {
    if g.nuevo {
        return Some(p.estado_desde.unwrap_or(match grupo {
            Grupo::PendienteConfirmacion => p.creado_en,
            _ => p.actualizado_en.unwrap_or(p.creado_en),
        }));
    }
    match anterior {
        Some(antes) if antes != grupo => Some(p.estado_desde.or(p.actualizado_en).unwrap_or(ahora)),
        _ => None,
    }
}

/// NOV-01 · Lo que se ve de la novedad de un pedido que cambió en una lista.
fn observacion(
    g: &Guardado,
    p: &PedidoRecibido,
    grupo: Grupo,
    anterior: Option<Grupo>,
    ahora: Timestamp,
) -> Observacion {
    let en_novedad = grupo == Grupo::Novedad;
    Observacion {
        pedido_id: g.id,
        entro: en_novedad && (g.nuevo || anterior.is_some_and(|a| a != grupo)),
        en_novedad,
        en: p
            .estado_desde
            .or(p.actualizado_en)
            .unwrap_or(if g.nuevo { p.creado_en } else { ahora }),
        texto: texto_de_novedad(p.novedad.as_deref()),
        soluciona: p.soluciona_novedad && !g.nuevo,
    }
}

async fn pais_de_la_fuente(c: &mut UnidadDeTrabajo, fuente: &Fuente) -> Result<String, ErrorPersistencia> {
    sqlx::query_scalar("SELECT pais FROM pedidos.fuente WHERE empresa_id = $1 AND id = $2")
        .bind(fuente.empresa.valor())
        .bind(fuente.id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .ok_or(ErrorPersistencia::FueraDeAlcance)
}

/// PED-03 · Los estados de la página (también los del historial de los pedidos completos): los que no existían
/// quedan con el grupo que sugieren las reglas. Devuelve el ID y el grupo de cada nombre, y los nombres nuevos.
async fn registrar_estados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pais: &str,
    pedidos: &[&PedidoRecibido],
) -> Result<(HashMap<String, (i64, Grupo)>, Vec<String>), ErrorPersistencia> {
    let mut nombres = Vec::new();
    let mut grupos = Vec::new();
    let del_historial = pedidos
        .iter()
        .flat_map(|p| p.historial.iter().flatten().map(|e| e.estado.as_str()));
    for estado in pedidos.iter().map(|p| p.estado.as_str()).chain(del_historial) {
        let nombre = nombre_de_estado(estado);
        if !nombres.contains(&nombre) {
            grupos.push(Grupo::sugerido(estado).clave());
            nombres.push(nombre);
        }
    }
    let nuevos: Vec<String> = sqlx::query_scalar(
        "INSERT INTO pedidos.estado_externo (empresa_id, pais, nombre, grupo_sugerido) \
         SELECT $1, $2, e.nombre, e.grupo::pedidos.grupo_estado FROM unnest($3::text[], $4::text[]) AS e(nombre, grupo) \
         ON CONFLICT (empresa_id, origen, pais, (nucleo.normalizar(nombre))) DO NOTHING RETURNING nombre",
    )
    .bind(empresa.valor())
    .bind(pais)
    .bind(&nombres)
    .bind(&grupos)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    // Los recién creados no se ven en el SELECT de la misma sentencia; en esta, sí.
    let filas: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT n.nombre, e.id, e.grupo::text FROM unnest($3::text[]) AS n(nombre) \
         JOIN pedidos.estado_externo e ON e.empresa_id = $1 AND e.origen = 'dropi' AND e.pais = $2 \
          AND nucleo.normalizar(e.nombre) = nucleo.normalizar(n.nombre)",
    )
    .bind(empresa.valor())
    .bind(pais)
    .bind(&nombres)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let mut ids = HashMap::with_capacity(filas.len());
    for (nombre, id, grupo) in filas {
        ids.insert(
            nombre,
            (id, Grupo::desde_clave(&grupo).ok_or_else(|| corrupto("grupo"))?),
        );
    }
    Ok((ids, nuevos))
}

/// Crea los nuevos y actualiza solo los que cambiaron (PED-01). Devuelve los que tocó.
async fn guardar_pedidos(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    filas: &[FilaPedido],
) -> Result<Vec<Guardado>, ErrorPersistencia> {
    let filas = serde_json::to_value(filas).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    // `grupo` lo pone el disparador con el del estado; el valor del INSERT no se usa.
    sqlx::query_as(
        "INSERT INTO pedidos.pedido AS p (empresa_id, fuente_id, id_externo, creado_en_origen, actualizado_en_origen, \
            fecha_creacion, estado_externo_id, grupo, cliente_id, nombre_cliente, telefono, departamento, ciudad, \
            municipio_id, direccion, transportadora, transportadora_id, guia, moneda, total, flete, tienda, \
            notas_origen, novedad, con_recaudo, resumen_productos, unidades) \
         SELECT $1, $2, f.id_externo, f.creado_en, f.actualizado_en, f.fecha_creacion, f.estado_id, 'sin_estado', \
            f.cliente_id, f.nombre_cliente, f.telefono, f.departamento, f.ciudad, f.municipio_id, f.direccion, \
            f.transportadora, f.transportadora_id, f.guia, f.moneda, f.total, f.flete, f.tienda, f.notas_origen, \
            f.novedad, f.con_recaudo, f.resumen_productos, f.unidades \
         FROM jsonb_to_recordset($3) AS f(id_externo bigint, creado_en timestamptz, actualizado_en timestamptz, \
            fecha_creacion date, estado_id bigint, cliente_id bigint, nombre_cliente text, telefono text, \
            departamento text, ciudad text, municipio_id integer, direccion text, transportadora text, \
            transportadora_id smallint, guia text, moneda text, total bigint, flete bigint, tienda text, \
            notas_origen text, novedad text, con_recaudo boolean, resumen_productos text, unidades integer) \
         ON CONFLICT (fuente_id, id_externo) DO UPDATE SET \
            creado_en_origen = EXCLUDED.creado_en_origen, \
            actualizado_en_origen = coalesce(EXCLUDED.actualizado_en_origen, p.actualizado_en_origen), \
            fecha_creacion = EXCLUDED.fecha_creacion, estado_externo_id = EXCLUDED.estado_externo_id, \
            cliente_id = EXCLUDED.cliente_id, nombre_cliente = EXCLUDED.nombre_cliente, telefono = EXCLUDED.telefono, \
            departamento = EXCLUDED.departamento, ciudad = EXCLUDED.ciudad, municipio_id = EXCLUDED.municipio_id, \
            direccion = EXCLUDED.direccion, transportadora = EXCLUDED.transportadora, \
            transportadora_id = EXCLUDED.transportadora_id, guia = EXCLUDED.guia, moneda = EXCLUDED.moneda, \
            total = EXCLUDED.total, flete = EXCLUDED.flete, tienda = EXCLUDED.tienda, \
            notas_origen = EXCLUDED.notas_origen, novedad = EXCLUDED.novedad, \
            con_recaudo = coalesce(EXCLUDED.con_recaudo, p.con_recaudo), \
            resumen_productos = EXCLUDED.resumen_productos, \
            unidades = EXCLUDED.unidades, retirado_en = NULL, sincronizado_en = now() \
         WHERE p.retirado_en IS NOT NULL OR \
            (p.creado_en_origen, coalesce(EXCLUDED.actualizado_en_origen, p.actualizado_en_origen), p.fecha_creacion, \
             p.estado_externo_id, p.cliente_id, p.nombre_cliente, p.telefono, p.departamento, p.ciudad, p.municipio_id, \
             p.direccion, p.transportadora, p.transportadora_id, p.guia, p.moneda, p.total, p.flete, p.tienda, \
             p.notas_origen, p.novedad, coalesce(EXCLUDED.con_recaudo, p.con_recaudo), p.resumen_productos, \
             p.unidades) IS DISTINCT FROM \
            (EXCLUDED.creado_en_origen, p.actualizado_en_origen, EXCLUDED.fecha_creacion, EXCLUDED.estado_externo_id, \
             EXCLUDED.cliente_id, EXCLUDED.nombre_cliente, EXCLUDED.telefono, EXCLUDED.departamento, EXCLUDED.ciudad, \
             EXCLUDED.municipio_id, EXCLUDED.direccion, EXCLUDED.transportadora, EXCLUDED.transportadora_id, \
             EXCLUDED.guia, EXCLUDED.moneda, EXCLUDED.total, EXCLUDED.flete, EXCLUDED.tienda, EXCLUDED.notas_origen, \
             EXCLUDED.novedad, p.con_recaudo, EXCLUDED.resumen_productos, EXCLUDED.unidades) \
         RETURNING p.id, p.id_externo, (xmax = 0) AS nuevo, p.grupo::text AS grupo, p.estado_externo_id",
    )
    .bind(fuente.empresa.valor())
    .bind(fuente.id)
    .bind(filas)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

/// Las líneas de los pedidos que cambiaron se reemplazan, cada una con su producto del catálogo (PED-08). El costo
/// (DIN-01) no se pierde: el del día del pedido que llega manda; si no llega, la línea conserva el que tenía (el mismo
/// producto en la misma posición) y, si no tenía, toma el precio de hoy que trae la lista.
async fn guardar_lineas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pais: &str,
    guardados: &[Guardado],
    pedidos: &HashMap<i64, &PedidoRecibido>,
) -> Result<(), ErrorPersistencia> {
    let mut filas = Vec::new();
    for g in guardados {
        let Some(p) = pedidos.get(&g.id_externo) else {
            continue;
        };
        for (i, l) in p.lineas.iter().enumerate() {
            filas.push(FilaLinea {
                pedido_id: g.id,
                posicion: i + 1,
                producto_id_externo: l.producto_id_externo,
                nombre_producto: cortar(&l.nombre, 300),
                cantidad: l.cantidad,
                producto_id: None,
                costo: l.costo.map(|x| x.max(0)),
                costo_del_pedido: l.costo_del_pedido && l.costo.is_some(),
            });
        }
    }
    let consulta: Vec<(Option<i64>, &str)> = filas
        .iter()
        .map(|f| (f.producto_id_externo, f.nombre_producto.as_str()))
        .collect();
    let productos = productos::api::reconocer(c, empresa, pais, &consulta).await?;
    for (fila, producto) in filas.iter_mut().zip(productos) {
        fila.producto_id = producto;
    }
    let ids: Vec<i64> = guardados.iter().map(|g| g.id).collect();
    let costos: HashMap<(i64, i64, Option<i64>), (i64, bool)> =
        sqlx::query_as::<_, (i64, i16, Option<i64>, i64, bool)>(
            "SELECT pedido_id, posicion, producto_id_externo, costo, costo_del_pedido FROM pedidos.linea \
             WHERE empresa_id = $1 AND pedido_id = ANY($2) AND costo IS NOT NULL",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .into_iter()
        .map(|(pedido, posicion, producto, costo, del_pedido)| {
            ((pedido, i64::from(posicion), producto), (costo, del_pedido))
        })
        .collect();
    for fila in &mut filas {
        if fila.costo_del_pedido {
            continue;
        }
        let posicion = i64::try_from(fila.posicion).unwrap_or(i64::MAX);
        if let Some((costo, del_pedido)) = costos.get(&(fila.pedido_id, posicion, fila.producto_id_externo)) {
            fila.costo = Some(*costo);
            fila.costo_del_pedido = *del_pedido;
        }
    }
    sqlx::query("DELETE FROM pedidos.linea WHERE empresa_id = $1 AND pedido_id = ANY($2)")
        .bind(empresa.valor())
        .bind(&ids)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    if filas.is_empty() {
        return Ok(());
    }
    let filas = serde_json::to_value(&filas).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    sqlx::query(
        "INSERT INTO pedidos.linea (empresa_id, pedido_id, posicion, producto_id_externo, nombre_producto, cantidad, \
            producto_id, costo, costo_del_pedido) \
         SELECT $1, f.pedido_id, f.posicion, f.producto_id_externo, f.nombre_producto, f.cantidad, f.producto_id, \
            f.costo, f.costo_del_pedido \
         FROM jsonb_to_recordset($2) AS f(pedido_id bigint, posicion smallint, producto_id_externo bigint, \
            nombre_producto text, cantidad integer, producto_id bigint, costo bigint, costo_del_pedido boolean)",
    )
    .bind(empresa.valor())
    .bind(filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Lo que sale del historial de los pedidos completos, con el grupo que la empresa le da a cada estado: sus novedades
/// (NOV-01), que reemplazan las que tenían, y sus momentos (LOG-02). Un pedido completo que llega sin historial queda
/// con sus momentos vacíos: ya se pidió, y no se vuelve a pedir por eso.
async fn guardar_lo_del_historial(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pedidos: &[&PedidoRecibido],
    estados: &HashMap<String, (i64, Grupo)>,
) -> Result<(), ErrorPersistencia> {
    let mut sus_novedades = Vec::new();
    let mut sus_momentos = Vec::new();
    for p in pedidos {
        let Some(historial) = p.historial.as_ref().filter(|h| !h.is_empty()) else {
            if p.dinero.is_some() {
                sus_momentos.push((p.id_externo, Momentos::default()));
            }
            continue;
        };
        let mut entradas = Vec::with_capacity(historial.len());
        for e in historial {
            let (_, grupo) = *estados
                .get(&nombre_de_estado(&e.estado))
                .ok_or_else(|| corrupto("estado del historial sin registrar"))?;
            entradas.push(Entrada {
                grupo,
                en: e.en,
                texto: e.novedad.as_deref(),
                soluciona: e.soluciona_novedad,
            });
        }
        let grupos: Vec<(Grupo, Timestamp)> = entradas.iter().map(|e| (e.grupo, e.en)).collect();
        sus_momentos.push((p.id_externo, Momentos::del_historial(&grupos)));
        sus_novedades.push((
            p.id_externo,
            reglas::del_historial(&entradas, p.novedad.as_deref()),
        ));
    }
    novedades::guardar_del_historial(c, fuente.empresa, fuente.id, &sus_novedades).await?;
    momentos::guardar(c, fuente.empresa, fuente.id, &sus_momentos).await
}

/// Guarda los cambios de grupo y devuelve los que sacaron a un pedido de pendiente.
async fn guardar_historial(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    filas: &[FilaHistorial],
) -> Result<Vec<SalidaDePendiente>, ErrorPersistencia> {
    if filas.is_empty() {
        return Ok(Vec::new());
    }
    let filas = serde_json::to_value(filas).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    let guardadas: Vec<(i64, i64, String, Option<String>, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "INSERT INTO pedidos.historial_estado (empresa_id, pedido_id, estado_externo_id, grupo, grupo_anterior, \
            ocurrido_en, fecha) \
         SELECT $1, f.pedido_id, f.estado_id, f.grupo::pedidos.grupo_estado, f.grupo_anterior::pedidos.grupo_estado, \
            f.ocurrido_en, f.fecha \
         FROM jsonb_to_recordset($2) AS f(pedido_id bigint, estado_id bigint, grupo text, grupo_anterior text, \
            ocurrido_en timestamptz, fecha date) \
         RETURNING id, pedido_id, grupo::text, grupo_anterior::text, ocurrido_en",
    )
    .bind(empresa.valor())
    .bind(filas)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(guardadas
        .into_iter()
        .filter(|(_, _, _, anterior, _)| anterior.as_deref() == Some(Grupo::PendienteConfirmacion.clave()))
        .map(|(historial, pedido, grupo, _, ocurrido_en)| SalidaDePendiente {
            historial,
            pedido,
            grupo,
            ocurrido_en: ocurrido_en.to_jiff(),
        })
        .collect())
}

/// Avisa a las pantallas abiertas de la empresa que sus pedidos cambiaron (NOT-04).
pub(crate) async fn avisar(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    let evento = Evento {
        empresa: Some(empresa.valor()),
        tema: TEMA,
    };
    EventosPg.publicar(c, evento).await
}

pub(crate) async fn retirar_ausentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    dia: Date,
    presentes: &[i64],
) -> Result<Retiro, ErrorPersistencia> {
    let guardados: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pedidos.pedido \
         WHERE empresa_id = $1 AND fuente_id = $2 AND fecha_creacion = $3 AND retirado_en IS NULL",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(dia.to_sqlx())
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let guardados = u32::try_from(guardados).unwrap_or(u32::MAX);
    let mut distintos: Vec<i64> = presentes.to_vec();
    distintos.sort_unstable();
    distintos.dedup();
    if !se_puede_retirar(distintos.len(), guardados as usize) {
        return Ok(Retiro {
            guardados,
            retirados: 0,
        });
    }
    let retirados = sqlx::query(
        "UPDATE pedidos.pedido SET retirado_en = now() \
         WHERE empresa_id = $1 AND fuente_id = $2 AND fecha_creacion = $3 AND retirado_en IS NULL \
           AND id_externo <> ALL($4)",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(dia.to_sqlx())
    .bind(&distintos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    if retirados > 0 {
        avisar(c, empresa).await?;
    }
    Ok(Retiro {
        guardados,
        retirados: u32::try_from(retirados).unwrap_or(u32::MAX),
    })
}

pub(crate) async fn ausentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    (desde, hasta): (Date, Date),
    estado: Option<&str>,
    presentes: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    sqlx::query_scalar(
        "SELECT p.id_externo FROM pedidos.pedido p \
         JOIN pedidos.estado_externo e ON e.empresa_id = p.empresa_id AND e.id = p.estado_externo_id \
         WHERE p.empresa_id = $1 AND p.fuente_id = $2 AND p.fecha_creacion BETWEEN $3 AND $4 \
           AND p.retirado_en IS NULL AND p.id_externo <> ALL($6) \
           AND ($5::text IS NULL OR nucleo.normalizar(e.nombre) = nucleo.normalizar($5)) \
         ORDER BY p.id_externo",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(desde.to_sqlx())
    .bind(hasta.to_sqlx())
    .bind(estado)
    .bind(presentes)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn retirar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    ids_externos: &[i64],
) -> Result<u32, ErrorPersistencia> {
    if ids_externos.is_empty() {
        return Ok(0);
    }
    let retirados = sqlx::query(
        "UPDATE pedidos.pedido SET retirado_en = now() \
         WHERE empresa_id = $1 AND fuente_id = $2 AND id_externo = ANY($3) AND retirado_en IS NULL",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(ids_externos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    if retirados > 0 {
        avisar(c, empresa).await?;
    }
    Ok(u32::try_from(retirados).unwrap_or(u32::MAX))
}

pub(crate) async fn guardados_por_dia(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    desde: Date,
    hasta: Date,
) -> Result<BTreeMap<Date, u32>, ErrorPersistencia> {
    let filas: Vec<(jiff_sqlx::Date, i64)> = sqlx::query_as(
        "SELECT fecha_creacion, count(*) FROM pedidos.pedido \
         WHERE empresa_id = $1 AND fuente_id = $2 AND fecha_creacion BETWEEN $3 AND $4 AND retirado_en IS NULL \
         GROUP BY fecha_creacion",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(desde.to_sqlx())
    .bind(hasta.to_sqlx())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(dia, n)| (dia.to_jiff(), u32::try_from(n).unwrap_or(u32::MAX)))
        .collect())
}

pub(crate) async fn crear_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    nombre: &str,
    pais: &str,
) -> Result<i64, ErrorPersistencia> {
    sqlx::query_scalar(
        "INSERT INTO pedidos.fuente (empresa_id, origen, nombre, pais) VALUES ($1, 'dropi', $2, $3) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(nombre)
    .bind(pais)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn renombrar_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    nombre: &str,
) -> Result<(), ErrorPersistencia> {
    sqlx::query("UPDATE pedidos.fuente SET nombre = $3 WHERE empresa_id = $1 AND id = $2")
        .bind(empresa.valor())
        .bind(fuente)
        .bind(nombre)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}

pub(crate) async fn ubicar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<(i64, i64)>, ErrorPersistencia> {
    sqlx::query_as("SELECT fuente_id, id_externo FROM pedidos.pedido WHERE empresa_id = $1 AND id = $2")
        .bind(empresa.valor())
        .bind(pedido)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)
}

pub(crate) async fn relacionar_producto(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    producto: i64,
    pais: &str,
    nombre: &str,
    ids_dropi: &[i64],
) -> Result<u64, ErrorPersistencia> {
    // Las dos actualizaciones tocan filas distintas: las que eran del producto y las que no. Solo cuentan los
    // pedidos de las cuentas del país del producto (ADR 0014): si cambió de país, suelta los del otro.
    let cambiadas: i64 = sqlx::query_scalar(
        "WITH del_pais AS ( \
           SELECT p.id FROM pedidos.pedido p \
           JOIN pedidos.fuente f ON f.empresa_id = p.empresa_id AND f.id = p.fuente_id \
           WHERE p.empresa_id = $1 AND f.pais = $5), \
         soltadas AS ( \
           UPDATE pedidos.linea SET producto_id = NULL \
           WHERE empresa_id = $1 AND producto_id = $2 \
             AND NOT (pedido_id IN (SELECT id FROM del_pais) \
                      AND (coalesce(producto_id_externo = ANY($4), false) \
                           OR nucleo.normalizar(nombre_producto) = nucleo.normalizar($3))) \
           RETURNING 1), \
         tomadas AS ( \
           UPDATE pedidos.linea SET producto_id = $2 \
           WHERE empresa_id = $1 AND producto_id IS DISTINCT FROM $2 \
             AND pedido_id IN (SELECT id FROM del_pais) \
             AND (producto_id_externo = ANY($4) \
                  OR (producto_id IS NULL AND nucleo.normalizar(nombre_producto) = nucleo.normalizar($3))) \
           RETURNING 1) \
         SELECT (SELECT count(*) FROM soltadas) + (SELECT count(*) FROM tomadas)",
    )
    .bind(empresa.valor())
    .bind(producto)
    .bind(nombre)
    .bind(ids_dropi)
    .bind(pais)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(u64::try_from(cambiadas).unwrap_or(0))
}
