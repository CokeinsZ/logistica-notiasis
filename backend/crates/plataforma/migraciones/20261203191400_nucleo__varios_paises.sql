-- ADR 0014 · Varios países. El celular se guarda con el prefijo de su país (57…, 502…): de 8 a 15
-- dígitos, como E.164 sin «+». El dinero es un entero en la unidad menor de su moneda.

ALTER DOMAIN nucleo.telefono DROP CONSTRAINT telefono_check;
ALTER DOMAIN nucleo.telefono ADD CONSTRAINT telefono_check CHECK (VALUE ~ '^[0-9]{8,15}$');

COMMENT ON DOMAIN nucleo.telefono IS 'Solo dígitos, con el prefijo de su país (E.164 sin «+»)';
COMMENT ON DOMAIN nucleo.dinero IS 'Entero en la unidad menor de su moneda (en pesos colombianos, la unidad)';
