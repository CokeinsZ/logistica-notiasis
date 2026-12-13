-- Módulo `empresas` · cada persona ve sus propios permisos en todas sus empresas (para el selector
-- y el menú), igual que ya ve sus propias membresías. Solo lectura y solo sus filas: la política
-- `por_empresa` (aislar_por_empresa) sigue gobernando las escrituras.
CREATE POLICY propios ON empresas.miembro_permiso FOR SELECT
  USING (usuario_id = (SELECT nucleo.usuario_actual()));
