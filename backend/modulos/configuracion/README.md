# Módulo `configuracion`

Ajustes de cada empresa (CFG-01): horario de día, anticipo, espera de la marca, alertas de Mi día y la zona horaria
principal de la empresa (su «hoy»; los pedidos siguen con la zona de su cuenta de Dropi, ADR 0014). La retención
de los datos de clientes no es un ajuste: son 3 meses para todas y la aplica operación
([política de datos](../../../docs/politica-de-datos.md)).

| | |
|---|---|
| Tabla | `configuracion.ajustes`, una fila por empresa, con RLS. Sin fila, rigen los valores del sistema actual |
| Reglas | Cualquier miembro los lee y solo un administrador los cambia. Concurrencia optimista: el `PUT` envía la `version` que leyó y, si otra persona los cambió antes, responde 409 `registro_cambiado`, como en todos los módulos |
| Rutas | `GET·PUT /configuracion` |
| Fachada (`api.rs`) | `para_gestion` (los ajustes que usa `gestion`: anticipo, espera, alertas y zona) y `zona_horaria` (la de la empresa; la usan `gestion`, `cortes`, `reportes`, `pedidos` y `empresas`, para las pausas activas) |
| Exportación (EMP-19) | `api::exportar`: los ajustes en CSV, para la exportación de la empresa |
| Efectos | Cada cambio queda en la auditoría (antes y después) y se publica en vivo (tema `configuracion`) |

Las horas de los cortes (CFG-02) viven en el módulo `cortes`; las etiquetas (CFG-03) y los motivos de cancelación
(CFG-04), en `gestion`.
