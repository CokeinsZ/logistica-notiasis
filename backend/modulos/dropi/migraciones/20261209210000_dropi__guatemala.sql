-- ADR 0014 · Guatemala: una tienda puede tener también una cuenta de Dropi de allá. Confirmado con su API el
-- 09/12/2026: la misma ruta (`/integrations/orders/myorders`) en api.dropi.gt, los montos en quetzales con
-- centavos (`36.54`) y los celulares de 8 dígitos, sin el prefijo.
INSERT INTO dropi.pais (codigo, nombre, moneda, decimales, zona_horaria, prefijo_telefono, digitos_celular, url_api)
VALUES ('GT', 'Guatemala', 'GTQ', 2, 'America/Guatemala', '502', 8, 'https://api.dropi.gt');
