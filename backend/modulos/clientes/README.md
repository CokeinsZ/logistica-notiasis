# Módulo `clientes`

Los clientes de cada empresa, reconocidos por su celular (CLI-01), y sus marcas (CLI-04, fase 8).

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `cliente` (celular único dentro de cada empresa) y `marca` (CLI-04, migración `20261212100000_clientes__marcas`). `solicitud_titular` (CLI-06) llega en la fase 9 |
| Fachada (`api.rs`) | `identificar`: la sincronización le pasa los celulares de una página de pedidos y recibe el ID de cada cliente. Crea los que no existían y les deja el nombre con que llegaron. `celulares`: para el WhatsApp. `marcas_vigentes`: para las alertas de `gestion` (GES-14). `borrar`: los clientes que se quedaron sin pedidos, con sus marcas, en el [borrado mensual](../../../docs/borrado-mensual.md). `Equipo`: los nombres de las personas (los da `app`). EMP-19: `exportar` (clientes y marcas en CSV, para la exportación de la empresa). |
| Casos de uso | `aplicacion/marcas.rs`: ver, poner y quitar las marcas de un cliente |
| Rutas | `GET·POST /clientes/{id}/marcas` · `DELETE /clientes/{cliente}/marcas/{id}` |
| Pantalla | `frontend/src/modulos/clientes/`: «Marcas del cliente» en la ficha de gestión; las alertas, en `gestion` |

## Reglas propias

1. **El celular es la identidad**: se guarda solo con dígitos y con el prefijo de su país (`nucleo.telefono`,
   E.164 sin «+», [ADR 0014](../../../docs/decisiones/0014-varios-paises.md)). El mismo número en dos empresas
   son dos clientes distintos.
2. **Corre en la transacción de quien llama**, con su empresa: un cliente nunca se cruza entre empresas.
3. Los datos del cliente son personales: no salen en los logs y solo los ve quien tiene `ver_clientes`.
4. **Marcas** (CLI-04): requiere anticipo, no despachar, fraude o preferente, con un motivo de 3 a 500 caracteres.
   Las ve quien gestiona pedidos o tiene `ver_clientes`; marca quien gestiona pedidos. Una vigente por tipo
   (`409 marca_repetida`). La quita quien la puso o un administrador (`403 marca_ajena`, como anular una gestión);
   quitarla deja quién y cuándo. La auditoría (`cliente.marcado`, `cliente.marca_quitada`) guarda el tipo, no el
   motivo (texto libre que puede tener datos del cliente). Se borran con el cliente.

## Pruebas

```bash
cargo test -p clientes                  # dominio y casos de uso de las marcas con dobles (sin base)
cargo test -p app --test clientes       # con PostgreSQL: un cliente por celular y empresa, nombre del último
cargo test -p app --test marcas         # con PostgreSQL: marcas, quién las quita, alertas, otra empresa
```
