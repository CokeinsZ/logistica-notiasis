-- Las transportadoras con que trabaja cada empresa (de los catálogos de sus países, que mantiene la plataforma),
-- con una nota suya. Son las que ofrecen sus formularios de recomendaciones y oficinas.
CREATE TABLE envios.transportadora_de_empresa (
  empresa_id         bigint NOT NULL REFERENCES empresas.empresa (id),
  transportadora_id  smallint NOT NULL REFERENCES envios.transportadora (id),
  nota               text CHECK (length(nota) <= 300),
  creado_en          timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (empresa_id, transportadora_id)
);
CREATE INDEX transportadora_de_empresa_transportadora_idx ON envios.transportadora_de_empresa (transportadora_id);
CALL nucleo.aislar_por_empresa('envios.transportadora_de_empresa');

-- Las empresas que ya existen se quedan con las que usan en sus recomendaciones y oficinas.
INSERT INTO envios.transportadora_de_empresa (empresa_id, transportadora_id)
SELECT empresa_id, transportadora_id FROM envios.recomendacion
UNION SELECT empresa_id, alterna_id FROM envios.recomendacion WHERE alterna_id IS NOT NULL
UNION SELECT empresa_id, transportadora_id FROM envios.oficina WHERE transportadora_id IS NOT NULL;
