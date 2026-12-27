-- Módulo `reportes` · Fase 14. Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- CAJ-01 · Lo que gastó cada tienda en un mes fuera de Dropi, escrito por un administrador: administrativos y
-- publicidad, en la unidad menor de la moneda de la tienda. `mes` es su primer día. `version`: concurrencia optimista.
-- No sale de los pedidos: el borrado mensual no lo toca.
CREATE TABLE reportes.costo_del_mes (
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  fuente_id       bigint NOT NULL,
  mes             date NOT NULL CHECK (extract(day FROM mes) = 1),
  moneda          text NOT NULL CHECK (moneda ~ '^[A-Z]{3}$'),
  administrativos bigint NOT NULL CHECK (administrativos BETWEEN 0 AND 1000000000000),
  publicidad      bigint NOT NULL CHECK (publicidad BETWEEN 0 AND 1000000000000),
  version         integer NOT NULL DEFAULT 1,
  actualizado_en  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT costo_del_mes_pk PRIMARY KEY (empresa_id, fuente_id, mes),
  CONSTRAINT costo_del_mes_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id)
);

CALL nucleo.aislar_por_empresa('reportes.costo_del_mes');

-- CAJ-04 · El valor de los pedidos confirmados de cada producto, para el simulador (también de lo que se borre).
ALTER TABLE reportes.logistica_borrada ADD COLUMN valor bigint NOT NULL DEFAULT 0;
