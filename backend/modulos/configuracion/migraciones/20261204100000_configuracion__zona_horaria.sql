-- Módulo `configuracion` · la zona horaria principal de la empresa (ADR 0014, punto 4): define su «hoy» (Mi
-- día, el día de cada gestión, los programados) y sus horarios. Los pedidos siguen con la zona de su cuenta.
-- Por ahora todas las empresas trabajan en Colombia; se podrá elegir cuando se habilite otro país.
ALTER TABLE configuracion.ajustes
  ADD COLUMN zona_horaria text NOT NULL DEFAULT 'America/Bogota'
    CHECK (zona_horaria ~ '^[A-Za-z]+(/[A-Za-z0-9_+-]+)*$' AND length(zona_horaria) <= 64);
