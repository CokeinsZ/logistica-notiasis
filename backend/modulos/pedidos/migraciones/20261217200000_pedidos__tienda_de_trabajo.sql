-- Módulo `pedidos` · la tienda de trabajo (17/12/2026): quien trabaja puede elegir una tienda (una fuente: una cuenta
-- de Dropi) y ver solo lo suyo. Dueño: backend/modulos/pedidos. Iguales a docs/diseno/esquema.sql.
--
-- 1. La búsqueda se puede limitar a una fuente antes de cortar en el límite; si no, una tienda con muchos pedidos
--    que coinciden recibiría menos de los que tiene. Se reemplaza la función, con un parámetro más (opcional: sin
--    él, todas las fuentes, como antes).
-- 2. Dos vistas publicadas para `reportes` y `cortes`: las fuentes de la empresa (sus tiendas) y la fuente de cada
--    pedido, también de los retirados (que `v_pedido` no trae), para contar por tienda las gestiones y las
--    atribuciones, que siguen contando aunque el pedido se retire.

DROP FUNCTION pedidos.buscar(text, integer);

CREATE FUNCTION pedidos.buscar(p_texto text, p_limite integer DEFAULT 100, p_fuente bigint DEFAULT NULL)
  RETURNS SETOF bigint
  LANGUAGE plpgsql STABLE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
  empresa  bigint := nucleo.empresa_actual();
  texto    text   := nucleo.normalizar(coalesce(p_texto, ''));
  digitos  text   := regexp_replace(coalesce(p_texto, ''), '[^0-9]', '', 'g');
  patron   text;
  fuente   text   := CASE WHEN p_fuente IS NULL THEN 'true' ELSE format('p.fuente_id = %s', p_fuente) END;
BEGIN
  IF empresa IS NULL OR length(texto) < 3 THEN
    RETURN;
  END IF;
  patron := '%' || replace(replace(replace(texto, '\', '\\'), '%', '\%'), '_', '\_') || '%';
  RETURN QUERY EXECUTE format($q$
    SELECT id FROM (
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE p.empresa_id = %1$s AND p.retirado_en IS NULL AND %7$s
        AND nucleo.normalizar(p.nombre_cliente || ' ' || p.resumen_productos || ' ' || p.ciudad || ' ' || coalesce(p.guia, '')) LIKE %2$L
      UNION
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE %3$s AND p.empresa_id = %1$s AND p.retirado_en IS NULL AND %7$s AND p.id_externo::text LIKE %4$L
      UNION
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE %5$s AND p.empresa_id = %1$s AND p.retirado_en IS NULL AND %7$s AND p.telefono_digitos LIKE %4$L
    ) r ORDER BY creado_en_origen DESC LIMIT %6$s$q$,
    empresa, patron, CASE WHEN length(digitos) >= 3 THEN 'true' ELSE 'false' END, '%' || digitos || '%',
    CASE WHEN length(digitos) >= 4 THEN 'true' ELSE 'false' END,
    greatest(1, least(coalesce(p_limite, 100), 500)), fuente);
END $$;

CREATE VIEW pedidos.v_fuente WITH (security_invoker = true) AS
SELECT f.id, f.empresa_id, f.nombre, f.pais
FROM pedidos.fuente f;

CREATE VIEW pedidos.v_fuente_del_pedido WITH (security_invoker = true) AS
SELECT p.id, p.empresa_id, p.fuente_id
FROM pedidos.pedido p;
