-- Datos de la prueba de carga (infra/carga/correr.sh): dos años de pedidos hasta hoy en las empresas «Carga A» a
-- «Carga D», como los deja la sincronización, con sus clientes, líneas, historial, gestiones y atribuciones.
-- «Carga A» queda con unos 1.000 pendientes (los de los últimos 4 días). «Carga E» queda vacía: trae su historial
-- del simulador durante la prueba. Se corre con el rol dueño, en la base desechable del proyecto notiasis-carga.
SELECT setseed(0.42);

CREATE TEMP TABLE plan (nombre text PRIMARY KEY, por_dia int NOT NULL);
INSERT INTO plan VALUES ('Carga A', 300), ('Carga B', 100), ('Carga C', 30), ('Carga D', 10);

DO $$
DECLARE
  cfg record; e bigint; f bigint; desde bigint; total int; clientes int;
BEGIN
  FOR cfg IN SELECT p.por_dia, x.id FROM plan p JOIN empresas.empresa x ON x.nombre = p.nombre LOOP
    e := cfg.id;
    total := cfg.por_dia * 730;
    clientes := greatest(100, total * 7 / 10);
    -- Cinco confirmadoras (sin contraseña: solo firman las gestiones).
    SELECT coalesce(max(id), 0) INTO desde FROM identidad.usuario;
    INSERT INTO identidad.usuario (usuario, nombre)
      SELECT 'conf-' || e || '-' || i, 'Confirmadora ' || i FROM generate_series(1, 5) i;
    INSERT INTO empresas.miembro (empresa_id, usuario_id, nombre_visible, estado)
      SELECT e, id, nombre, 'activo' FROM identidad.usuario WHERE id > desde;
    INSERT INTO pedidos.fuente (empresa_id, origen, nombre, pais) VALUES (e, 'dropi', 'Cuenta principal', 'CO')
      RETURNING id INTO f;
    INSERT INTO pedidos.estado_externo (empresa_id, pais, nombre, grupo_sugerido)
      SELECT e, 'CO', nombre, grupo::pedidos.grupo_estado FROM (VALUES
        ('PENDIENTE CONFIRMACION', 'pendiente_confirmacion'), ('CANCELADO', 'cancelado'), ('GUIA_GENERADA', 'por_despachar'),
        ('EN TRANSITO', 'en_camino'), ('EN OFICINA', 'en_oficina'), ('NOVEDAD', 'novedad'), ('ENTREGADO', 'entregado'),
        ('DEVOLUCION', 'devolucion'), ('INDEMNIZADA', 'indemnizado_perdido')) v(nombre, grupo)
      ON CONFLICT DO NOTHING;
    INSERT INTO clientes.cliente (empresa_id, telefono, nombre)
      SELECT DISTINCT ON (tel) e, tel, 'Cliente ' || i
      FROM (SELECT (573000000000 + floor(random() * 99999999))::bigint::text AS tel, i FROM generate_series(1, clientes) i) s;
    -- Parejos en dos años hasta ahora; los de los últimos 4 días siguen casi todos pendientes.
    INSERT INTO pedidos.pedido (empresa_id, fuente_id, id_externo, creado_en_origen, fecha_creacion, estado_externo_id, cliente_id,
                                nombre_cliente, telefono, departamento, ciudad, direccion, transportadora, guia, moneda, total, flete,
                                resumen_productos, unidades)
    SELECT e, f, 90000000 + i, creado, (creado AT TIME ZONE 'America/Bogota')::date,
           (SELECT id FROM pedidos.estado_externo WHERE empresa_id = e AND nombre = CASE
              WHEN creado > now() - interval '4 days' AND r < 0.85 THEN 'PENDIENTE CONFIRMACION'
              WHEN r < 0.15 THEN 'CANCELADO'  WHEN r < 0.20 THEN 'GUIA_GENERADA' WHEN r < 0.30 THEN 'EN TRANSITO'
              WHEN r < 0.35 THEN 'EN OFICINA' WHEN r < 0.40 THEN 'NOVEDAD'       WHEN r < 0.85 THEN 'ENTREGADO'
              WHEN r < 0.99 THEN 'DEVOLUCION' ELSE 'INDEMNIZADA' END),
           (SELECT min(id) FROM clientes.cliente WHERE empresa_id = e) + floor(random() * (clientes * 0.99))::bigint,
           (ARRAY['María', 'José', 'Luz', 'Carlos', 'Ana', 'Jorge', 'Diana', 'Luis'])[1 + floor(random() * 8)::int] || ' ' ||
           (ARRAY['Gómez', 'Pérez', 'Rodríguez', 'López', 'Martínez', 'Díaz', 'Torres', 'Ramírez'])[1 + floor(random() * 8)::int],
           '+57 3' || lpad(floor(random() * 999999999)::bigint::text, 9, '0'),
           'ANTIOQUIA', (ARRAY['MEDELLIN', 'BOGOTA', 'CALI', 'QUIBDO', 'PASTO', 'NEIVA', 'TUNJA', 'ARAUCA'])[1 + floor(random() * 8)::int],
           'Calle ' || floor(random() * 100) || ' # ' || floor(random() * 100) || '-' || floor(random() * 50),
           (ARRAY['TCC', 'ENVIA', 'COORDINADORA', 'INTERRAPIDISIMO'])[1 + floor(random() * 4)::int],
           'G' || (10000000 + i), 'COP', (49900 + floor(random() * 6) * 20000)::bigint, 9900, '1 x PRODUCTO ' || floor(random() * 200), 1
    FROM (SELECT i, now() - interval '730 days' + i * (interval '730 days' / total) AS creado, random() AS r
          FROM generate_series(1, total) i) s;
  END LOOP;
END $$;

-- Los clientes que faltaron (por el DISTINCT ON) se dejan sin cliente.
UPDATE pedidos.pedido p SET cliente_id = NULL
WHERE NOT EXISTS (SELECT 1 FROM clientes.cliente c WHERE c.empresa_id = p.empresa_id AND c.id = p.cliente_id);

INSERT INTO pedidos.linea (empresa_id, pedido_id, posicion, producto_id_externo, nombre_producto, cantidad)
SELECT empresa_id, id, 1, 1000 + floor(random() * 200)::bigint, 'PRODUCTO ' || floor(random() * 200), 1 + floor(random() * 3)::int
FROM pedidos.pedido;

-- Historial: todos nacen pendientes; los que salieron, a las 20 horas.
INSERT INTO pedidos.historial_estado (empresa_id, pedido_id, estado_externo_id, grupo, grupo_anterior, ocurrido_en, fecha)
SELECT p.empresa_id, p.id, e.id, 'pendiente_confirmacion', NULL, p.creado_en_origen, p.fecha_creacion
FROM pedidos.pedido p JOIN pedidos.estado_externo e ON e.empresa_id = p.empresa_id AND e.nombre = 'PENDIENTE CONFIRMACION';
INSERT INTO pedidos.historial_estado (empresa_id, pedido_id, estado_externo_id, grupo, grupo_anterior, ocurrido_en, fecha)
SELECT empresa_id, id, estado_externo_id, grupo, 'pendiente_confirmacion', creado_en_origen + interval '20 hours',
       ((creado_en_origen + interval '20 hours') AT TIME ZONE 'America/Bogota')::date
FROM pedidos.pedido WHERE grupo <> 'pendiente_confirmacion';

-- Gestiones como las de una confirmadora: un aviso a las 2 horas y, si salió, la marca que corresponde a las 4. La
-- mitad de los pendientes ya tiene su aviso.
INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, hora_operacion)
SELECT g.empresa_id, g.pedido_id, g.resultado, g.usuario_id, g.registrada_en,
       (g.registrada_en AT TIME ZONE 'America/Bogota')::date, (g.registrada_en AT TIME ZONE 'America/Bogota')::time
FROM (
  SELECT p.empresa_id, p.id AS pedido_id, k.resultado::gestion.resultado,
         m.primera + floor(random() * 5)::bigint AS usuario_id,
         p.creado_en_origen + k.horas * interval '1 hour' AS registrada_en
  FROM pedidos.pedido p
  JOIN (SELECT empresa_id, min(usuario_id) AS primera FROM empresas.miembro WHERE NOT es_propietario GROUP BY empresa_id) m
    ON m.empresa_id = p.empresa_id
  CROSS JOIN LATERAL (VALUES
      ('aviso_1', 2, p.grupo <> 'pendiente_confirmacion' OR random() < 0.5),
      (CASE WHEN p.grupo = 'cancelado' THEN 'cancelado' ELSE 'confirmado' END, 4, p.grupo <> 'pendiente_confirmacion')
    ) k (resultado, horas, va)
  WHERE k.va AND p.creado_en_origen + k.horas * interval '1 hour' < now()
) g;

INSERT INTO gestion.atribucion (historial_estado_id, empresa_id, pedido_id, resultado, ocurrido_en, fecha_operacion)
SELECT id, empresa_id, pedido_id, CASE WHEN grupo = 'cancelado' THEN 'cancelado' ELSE 'confirmado' END::gestion.resultado,
       ocurrido_en, fecha
FROM pedidos.historial_estado WHERE grupo_anterior = 'pendiente_confirmacion';

VACUUM ANALYZE;

SELECT e.nombre AS empresa, count(*) AS pedidos, count(*) FILTER (WHERE p.grupo = 'pendiente_confirmacion') AS pendientes
FROM pedidos.pedido p JOIN empresas.empresa e ON e.id = p.empresa_id GROUP BY e.nombre ORDER BY 1;
SELECT (SELECT count(*) FROM gestion.gestion) AS gestiones, (SELECT count(*) FROM pedidos.historial_estado) AS historial,
       pg_size_pretty(pg_database_size(current_database())) AS tamano;
