//! LOG-02 · Los momentos de los pedidos según su historial en el origen (`pedidos.momentos`), que publica
//! `pedidos.v_momentos`. La fila de un pedido dice también que ya se leyó su historial: sin ella, `dinero` lo vuelve a
//! pedir completo.

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use serde::Serialize;

use crate::dominio::momentos::Momentos;

#[derive(Serialize)]
struct FilaMomentos {
    id_externo: i64,
    confirmado: Option<String>,
    despachado: Option<String>,
    entregado: Option<String>,
    devuelto: Option<String>,
}

/// Guarda los momentos de esos pedidos, por su número en el origen. Uno que ya se sabía y no llega se conserva.
pub(crate) async fn guardar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    pedidos: &[(i64, Momentos)],
) -> Result<(), ErrorPersistencia> {
    if pedidos.is_empty() {
        return Ok(());
    }
    let filas: Vec<FilaMomentos> = pedidos
        .iter()
        .map(|(id_externo, m)| FilaMomentos {
            id_externo: *id_externo,
            confirmado: m.confirmado.map(|t| t.to_string()),
            despachado: m.despachado.map(|t| t.to_string()),
            entregado: m.entregado.map(|t| t.to_string()),
            devuelto: m.devuelto.map(|t| t.to_string()),
        })
        .collect();
    let filas = serde_json::to_value(&filas).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    sqlx::query(
        "INSERT INTO pedidos.momentos AS m (empresa_id, pedido_id, confirmado_en, despachado_en, entregado_en, \
            devuelto_en) \
         SELECT p.empresa_id, p.id, f.confirmado, f.despachado, f.entregado, f.devuelto \
         FROM jsonb_to_recordset($3) AS f(id_externo bigint, confirmado timestamptz, despachado timestamptz, \
            entregado timestamptz, devuelto timestamptz) \
         JOIN pedidos.pedido p ON p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = f.id_externo \
         ON CONFLICT (pedido_id) DO UPDATE SET \
            confirmado_en = coalesce(EXCLUDED.confirmado_en, m.confirmado_en), \
            despachado_en = coalesce(EXCLUDED.despachado_en, m.despachado_en), \
            entregado_en = coalesce(EXCLUDED.entregado_en, m.entregado_en), \
            devuelto_en = coalesce(EXCLUDED.devuelto_en, m.devuelto_en)",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}
