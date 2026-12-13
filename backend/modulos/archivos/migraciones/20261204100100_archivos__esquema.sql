-- Módulo `archivos` · comprobantes de anticipo (GES-17): imágenes o PDF que sube una persona de la empresa.
-- Dueño: backend/modulos/archivos. Igual a docs/diseno/esquema.sql. El contenido va en el disco (volumen
-- `archivos`), en una carpeta por empresa y con un nombre aleatorio: nunca el que envía la persona.

CREATE SCHEMA archivos;

CREATE TABLE archivos.archivo (
  id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id       bigint NOT NULL REFERENCES empresas.empresa (id),
  tipo_mime        text NOT NULL CHECK (tipo_mime IN ('image/jpeg', 'image/png', 'image/webp', 'application/pdf')),
  tamano_bytes     integer NOT NULL CHECK (tamano_bytes BETWEEN 1 AND 10485760),
  sha256           bytea NOT NULL CHECK (octet_length(sha256) = 32),
  ruta             text NOT NULL,                  -- <empresa>/<aleatorio>: nunca el nombre que envía el usuario
  nombre_original  text CHECK (length(nombre_original) <= 200),
  subido_por       bigint NOT NULL,
  subido_en        timestamptz NOT NULL DEFAULT now(),
  borrado_en       timestamptz,
  CONSTRAINT archivo_ruta_uk     UNIQUE (ruta),
  CONSTRAINT archivo_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT archivo_autor_fk    FOREIGN KEY (empresa_id, subido_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);
CALL nucleo.aislar_por_empresa('archivos.archivo');
