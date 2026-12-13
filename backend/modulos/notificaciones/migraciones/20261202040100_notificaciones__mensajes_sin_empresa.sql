-- Módulo `notificaciones` · los mensajes sin empresa (correos de acceso) solo los encola la
-- plataforma, como en el diseño (docs/diseno/esquema.sql y su prueba «los mensajes sin empresa solo
-- los encola la plataforma»). La primera versión dejaba encolarlos sin empresa elegida.
DROP POLICY por_empresa ON notificaciones.mensaje;
CALL nucleo.aislar_por_empresa('notificaciones.mensaje');
