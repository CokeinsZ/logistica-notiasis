-- Módulo `pedidos` · las novedades de cada pedido (fase 12, lo que se toma de Optimux: NOV-01, 22/12/2026). Dueño:
-- backend/modulos/pedidos. Iguales a docs/diseno/esquema.sql.

-- Los motivos de novedad de la empresa y sus reglas: el motivo de una novedad es el primero, por `orden`, que tenga
-- alguna de sus `palabras` (o frases) en el texto que reportó la transportadora, sin contar mayúsculas ni tildes. Los
-- edita un administrador con concurrencia optimista (`version`); cada cambio vuelve a clasificar las novedades.
CREATE TABLE pedidos.motivo_novedad (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre      text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  palabras    text[] NOT NULL CHECK (cardinality(palabras) BETWEEN 1 AND 40),
  orden       smallint NOT NULL DEFAULT 0,
  version     integer NOT NULL DEFAULT 1,
  CONSTRAINT motivo_novedad_empresa_uk UNIQUE (empresa_id, id)
);
CREATE UNIQUE INDEX motivo_novedad_nombre_uk ON pedidos.motivo_novedad (empresa_id, nucleo.normalizar(nombre));

-- Cada novedad de un pedido: cuándo entró en novedad, lo que reportó la transportadora (`novedad_servientrega` de
-- Dropi: puede traer el nombre del cliente escrito por el mensajero, así que es un dato personal del pedido, nunca en
-- logs ni en la auditoría, y se borra con él), su motivo y cuándo se solucionó en el origen («NOVEDAD SOLUCIONADA»).
-- `del_historial`: vino del historial del pedido completo (exacta); si no, se vio en la sincronización y la reemplaza
-- el historial cuando llega.
CREATE TABLE pedidos.novedad (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id      bigint NOT NULL,
  pedido_id       bigint NOT NULL,
  ocurrida_en     timestamptz NOT NULL,
  texto           text CHECK (length(texto) <= 300),
  motivo_id       bigint,
  solucionada_en  timestamptz,
  del_historial   boolean NOT NULL DEFAULT false,
  CONSTRAINT novedad_pedido_fk FOREIGN KEY (empresa_id, pedido_id)
    REFERENCES pedidos.pedido (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT novedad_motivo_fk FOREIGN KEY (empresa_id, motivo_id)
    REFERENCES pedidos.motivo_novedad (empresa_id, id)
);
CREATE INDEX novedad_pedido_idx ON pedidos.novedad (pedido_id, ocurrida_en);
CREATE INDEX novedad_motivo_idx ON pedidos.novedad (empresa_id, motivo_id) WHERE motivo_id IS NOT NULL;

CALL nucleo.aislar_por_empresa('pedidos.motivo_novedad');
CALL nucleo.aislar_por_empresa('pedidos.novedad');

-- DIN-03 y NOV-01 · Si el detalle ya trajo el historial de novedades del pedido. Los pedidos que se pidieron en la fase
-- 11 (sin leerlo) y pasaron por novedad se vuelven a pedir una vez.
ALTER TABLE pedidos.dinero ADD COLUMN novedades_leidas boolean NOT NULL DEFAULT false;

-- El motivo de un texto de novedad con las reglas de la empresa (NULL: sin texto o ninguna regla).
CREATE FUNCTION pedidos.motivo_de_novedad(p_empresa bigint, p_texto text) RETURNS bigint
  LANGUAGE sql STABLE STRICT
  RETURN (
    SELECT m.id FROM pedidos.motivo_novedad m
    WHERE m.empresa_id = p_empresa
      AND EXISTS (SELECT 1 FROM unnest(m.palabras) AS w(palabra)
                  WHERE strpos(nucleo.normalizar(p_texto), nucleo.normalizar(w.palabra)) > 0)
    ORDER BY m.orden, m.id
    LIMIT 1
  );

-- Los motivos con que empieza cada empresa, armados con los textos que manda Dropi (muestras del 01/12/2026). El orden
-- decide: «no cancela el valor» es «No tiene el dinero» antes que «Cancelado por el cliente». Si ya hay uno con ese
-- nombre, se deja como está.
CREATE PROCEDURE pedidos.sembrar_motivos_de_novedad(p_empresa bigint)
  LANGUAGE sql
BEGIN ATOMIC
  INSERT INTO pedidos.motivo_novedad (empresa_id, nombre, palabras, orden)
  SELECT p_empresa, m.nombre, m.palabras, m.orden
  FROM (VALUES
    ('No hay quien reciba', ARRAY['no hay quien reciba', 'nadie recibe', 'no hay nadie', 'no se encuentra',
                                  'ausente', 'cerrado'], 1),
    ('No contesta', ARRAY['no contesta', 'no responde', 'apagado', 'fuera de servicio', 'buzon',
                          'numero errado', 'numero equivocado', 'telefono errado', 'sin contacto',
                          'no se logra contacto'], 2),
    ('Rechaza el pedido', ARRAY['rehusa', 'rechaza', 'no acepta', 'no lo quiere', 'no quiere', 'no lo pidio',
                                'no solicito'], 3),
    ('No tiene el dinero', ARRAY['dinero', 'plata', 'no pagara', 'no paga', 'no cancela'], 4),
    ('Cancelado por el cliente', ARRAY['cancelad', 'desiste', 'ya no lo necesita'], 5),
    ('Dirección errada o incompleta', ARRAY['direccion', 'no existe', 'barrio', 'nomenclatura',
                                            'dificil acceso', 'zona roja'], 6),
    ('Pide otra fecha', ARRAY['nueva fecha', 'otra fecha', 'reprogram', 'coordinar', 'cita previa', 'agendar',
                              'programar', 'aplaza'], 7),
    ('Visita sin entrega', ARRAY['se visita', 'no se logra entrega', 'intento de entrega',
                                 'no se pudo entregar'], 8)
  ) AS m(nombre, palabras, orden)
  ON CONFLICT (empresa_id, (nucleo.normalizar(nombre))) DO NOTHING;
END;

DO $$
DECLARE e bigint;
BEGIN
  FOR e IN SELECT id FROM empresas.empresa LOOP
    CALL pedidos.sembrar_motivos_de_novedad(e);
  END LOOP;
END $$;

-- Lo que ya había: cada entrada al grupo novedad del historial de estados es una novedad. Solo la última tiene texto (el
-- que tiene ahora el pedido: Dropi deja el de la última), y se da por solucionada si después, antes de la siguiente,
-- pasó por un estado «solucionada». El detalle de esos pedidos se vuelve a pedir y las reemplaza por las exactas.
INSERT INTO pedidos.novedad (empresa_id, pedido_id, ocurrida_en, texto, solucionada_en)
SELECT h.empresa_id, h.pedido_id, h.ocurrido_en,
       CASE WHEN h.siguiente IS NULL THEN nullif(btrim(p.novedad), '') END,
       (SELECT min(x.ocurrido_en)
        FROM pedidos.historial_estado x
        JOIN pedidos.estado_externo e ON e.id = x.estado_externo_id
        WHERE x.pedido_id = h.pedido_id AND x.ocurrido_en >= h.ocurrido_en
          AND (h.siguiente IS NULL OR x.ocurrido_en < h.siguiente)
          AND nucleo.normalizar(e.nombre) LIKE '%solucionad%')
FROM (
  SELECT h.empresa_id, h.pedido_id, h.ocurrido_en,
         lead(h.ocurrido_en) OVER (PARTITION BY h.pedido_id ORDER BY h.ocurrido_en, h.id) AS siguiente
  FROM pedidos.historial_estado h
  WHERE h.grupo = 'novedad'
) h
JOIN pedidos.pedido p ON p.id = h.pedido_id;

UPDATE pedidos.novedad SET motivo_id = pedidos.motivo_de_novedad(empresa_id, texto) WHERE texto IS NOT NULL;

-- Vistas publicadas para `reportes` (contratos de lectura, sin datos personales ni los retirados): cada novedad sin su
-- texto (solo si lo tuvo), con su motivo y su solución en el origen; y los motivos con su nombre.
CREATE VIEW pedidos.v_novedad WITH (security_invoker = true) AS
SELECT n.id, n.empresa_id, n.pedido_id, n.ocurrida_en, n.motivo_id, n.texto IS NOT NULL AS con_texto,
       n.solucionada_en
FROM pedidos.novedad n
JOIN pedidos.pedido p ON p.id = n.pedido_id
WHERE p.retirado_en IS NULL;

CREATE VIEW pedidos.v_motivo_novedad WITH (security_invoker = true) AS
SELECT m.id, m.empresa_id, m.nombre, m.orden
FROM pedidos.motivo_novedad m;
