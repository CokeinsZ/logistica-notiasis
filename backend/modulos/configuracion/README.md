# Módulo `configuracion`

Ajustes de cada empresa (CFG-01): horario de día, anticipo, espera de la marca y alertas de Mi día. La retención
de los datos de clientes no es un ajuste: son 3 meses para todas y la aplica operación
([política de datos](../../../docs/politica-de-datos.md)).

| | |
|---|---|
| Tabla | `configuracion.ajustes`, una fila por empresa, con RLS. Sin fila, rigen los valores del sistema actual |
| Reglas | Cualquier miembro los lee y solo un administrador los cambia. Concurrencia optimista: el `PUT` envía la `version` que leyó y, si otra persona los cambió antes, responde 409 `registro_cambiado`, como en todos los módulos |
| Rutas | `GET·PUT /configuracion` |
| Exportación (EMP-19) | `api::exportar`: los ajustes en CSV, para la exportación de la empresa |
| Efectos | Cada cambio queda en la auditoría (antes y después) y se publica en vivo (tema `configuracion`) |

Las horas de los cortes (CFG-02), las etiquetas (CFG-03) y los motivos (CFG-04) llegan con sus fases.
