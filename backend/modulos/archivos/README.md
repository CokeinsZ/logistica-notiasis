# Módulo `archivos`

Comprobantes de anticipo de cada empresa (GES-17): imagen o PDF, en una carpeta por empresa y con enlaces
firmados que vencen.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `archivo` (tipo, tamaño, SHA-256, ruta, nombre para mostrar, quién lo subió). El contenido va en disco, no en la base |
| Disco | `NOTIASIS_DIRECTORIO_ARCHIVOS` (`/datos/archivos` en la imagen, volumen `archivos` de Compose): `{empresa}/{32 hex}`. Se escribe en `.parcial` y se renombra |
| Fachada (`api.rs`) | `Enlaces::ver`: el archivo con su enlace firmado, para la ficha de gestión (lo usa `gestion`). Para el [borrado mensual](../../../docs/borrado-mensual.md): `borrar_viejos` (los de los anticipos borrados y los subidos hasta ese día que nadie usa) y `borrar_del_disco`, después de confirmar la transacción. EMP-19: `exportar` (la lista de los comprobantes, sin su ruta en el disco), `guardados` y `leer` (su contenido, para el ZIP). |
| Casos de uso | `aplicacion/mod.rs`: subir y descargar |
| Rutas | `POST /archivos?nombre=` (cuerpo crudo, hasta 10 MB) · `GET /archivos/{empresa}/{id}?vence=&firma=` (sin sesión) |
| Pantalla | El formulario de anticipo de la ficha de gestión (`frontend/src/modulos/gestion/SeccionAnticipo.tsx`) |

Quién puede qué:

- **`gestionar_pedidos`**: sube comprobantes.
- **Cualquiera con el enlace**, mientras no venza: lo ve. El enlace solo lo entrega la ficha de gestión, a
  quien puede verla.

## Reglas propias

1. **El tipo sale del contenido**, no del nombre ni del `Content-Type`: JPEG, PNG, WebP o PDF por sus primeros
   bytes. Vacío → `422 archivo_vacio`; otro tipo → `422 tipo_de_archivo`; más de 10 MB → `413
   archivo_grande`.
2. **Enlaces firmados** (por qué no la sesión: un `<img src>` no manda `X-Notiasis-Empresa`): HMAC-SHA256 de
   `"{empresa}.{archivo}.{vence}"` con una clave derivada por HKDF de `NOTIASIS_CLAVE_CIFRADO` (sal
   `notiasis-archivos-v1`). Vencen en una hora. Una firma que no corresponde da `404 archivo_no_encontrado` (no
   dice si existe); uno vencido, `403 enlace_vencido`. Al rotar `NOTIASIS_CLAVE_CIFRADO` los enlaces abiertos
   dejan de servir: basta volver a abrir la ficha.
3. **Al descargar**: `Content-Type` del tipo detectado, `X-Content-Type-Options: nosniff`,
   `Content-Disposition: inline` con el nombre saneado, `Cache-Control: private, max-age=3600` y una CSP con
   `sandbox` (un PDF no ejecuta nada en el sitio).
4. El nombre para mostrar se limpia (sin carpetas ni caracteres de control, hasta 200 caracteres).
5. Si la fila no se guarda, el archivo se borra del disco. Un comprobante de otra empresa no se puede usar en
   un anticipo (la llave foránea compuesta con `empresa_id`).

## Pruebas

```bash
cargo test -p archivos                  # tipos, nombres, disco, firmas y casos de uso con dobles
cargo test -p app --test archivos       # con PostgreSQL: subir, ver con el enlace, errores y otra empresa
```
