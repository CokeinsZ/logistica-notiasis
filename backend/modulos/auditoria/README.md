# Módulo `auditoria`

Registro de **solo inserción** de las acciones sensibles (AUD-01) y su consulta (AUD-02).

- **Qué se registra**: la lista de acciones está en
  [acceso-y-empresas.md §5](../../../docs/diseno/acceso-y-empresas.md).
- **Qué nunca se guarda**: contraseñas, tokens ni datos personales de clientes.

| | |
|---|---|
| Tabla | `auditoria.registro`. Un *trigger* impide `UPDATE`, `DELETE` y `TRUNCATE`, y `notiasis_app` tampoco tiene esos permisos |
| Aislamiento | RLS: cada empresa ve lo suyo. La plataforma ve todo, incluidos los accesos, que no son de ninguna empresa |
| API | [`api::Auditar`](src/api.rs): los demás módulos registran dentro de su propia transacción (si la acción se revierte, el registro también). Hay `AuditoriaPg` y `AuditoriaEnMemoria` para las pruebas |
| Rutas | `GET /auditoria` (administradores) · `GET /plataforma/auditoria` (superadministradores). Paginación por cursor (`antes_de`) |
| Exportación (EMP-19) | `api::exportar`: el registro de la empresa en CSV, para su exportación |
