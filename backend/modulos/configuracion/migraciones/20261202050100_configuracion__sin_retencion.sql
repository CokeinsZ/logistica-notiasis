-- 02/12/2026: el sistema no borra datos de clientes por su cuenta. La retención (3 meses) la aplica
-- operación a mano, así que el ajuste por empresa sobra (docs/politica-de-datos.md).
ALTER TABLE configuracion.ajustes DROP COLUMN meses_retencion_clientes;
