//! Repositorio de empresas con PostgreSQL (esquema `empresas`). La RLS limita cada consulta a la
//! empresa del alcance; además, toda consulta filtra por empresa (defensa en profundidad).

use async_trait::async_trait;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{
    EmpresaConUso, EmpresaNueva, Entrada, Invitacion, InvitacionNueva, MiEmpresa, Pausa, Perfil,
    RepositorioEmpresas,
};
use crate::dominio::{Empresa, EstadoEmpresa, EstadoMiembro, Miembro, TipoInvitacion};

/// El último acceso de un miembro se anota como mucho cada 15 minutos.
const INTERVALO_ULTIMO_ACCESO: SignedDuration = SignedDuration::from_mins(15);

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct EmpresasPg;

/// EMP-21 · Las pausas (`pa`) con el nombre visible de cada persona (`m`).
const CONSULTA_PAUSAS: &str = "SELECT pa.id, pa.usuario_id, m.nombre_visible AS nombre, pa.inicio, pa.fin, pa.creada_por \
                               FROM empresas.pausa pa \
                               JOIN empresas.miembro m ON m.empresa_id = pa.empresa_id AND m.usuario_id = pa.usuario_id";

#[derive(sqlx::FromRow)]
struct FilaPausa {
    id: i64,
    usuario_id: i64,
    nombre: String,
    inicio: jiff_sqlx::Timestamp,
    fin: jiff_sqlx::Timestamp,
    creada_por: i64,
}

impl From<FilaPausa> for Pausa {
    fn from(f: FilaPausa) -> Self {
        Self {
            id: f.id,
            usuario: IdUsuario::nuevo(f.usuario_id),
            nombre: f.nombre,
            inicio: f.inicio.to_jiff(),
            fin: f.fin.to_jiff(),
            creada_por: IdUsuario::nuevo(f.creada_por),
        }
    }
}

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

fn rol(clave: &str) -> Result<Rol, ErrorPersistencia> {
    Rol::desde_clave(clave).ok_or_else(|| corrupto("rol"))
}

fn permisos(claves: Vec<String>) -> Vec<Permiso> {
    claves.iter().filter_map(|c| Permiso::desde_clave(c)).collect()
}

fn claves(permisos: &[Permiso]) -> Vec<&'static str> {
    permisos.iter().map(|p| p.clave()).collect()
}

#[derive(sqlx::FromRow)]
struct FilaEmpresa {
    id: i64,
    nombre: String,
    nit: Option<String>,
    estado: String,
    aprobada_por: Option<i64>,
    aprobada_en: Option<jiff_sqlx::Timestamp>,
    suspendida_en: Option<jiff_sqlx::Timestamp>,
    motivo_suspension: Option<String>,
    creado_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaEmpresa> for Empresa {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaEmpresa) -> Result<Self, Self::Error> {
        Ok(Self {
            id: IdEmpresa::nuevo(f.id),
            nombre: f.nombre,
            nit: f.nit,
            estado: EstadoEmpresa::desde_clave(&f.estado).ok_or_else(|| corrupto("estado de empresa"))?,
            aprobada_por: f.aprobada_por.map(IdUsuario::nuevo),
            aprobada_en: f.aprobada_en.map(|t| t.to_jiff()),
            suspendida_en: f.suspendida_en.map(|t| t.to_jiff()),
            motivo_suspension: f.motivo_suspension,
            creado_en: f.creado_en.to_jiff(),
        })
    }
}

const COLUMNAS_EMPRESA: &str = "e.id, e.nombre, e.nit, e.estado::text AS estado, e.aprobada_por, e.aprobada_en, \
                                e.suspendida_en, e.motivo_suspension, e.creado_en";

#[derive(sqlx::FromRow)]
struct FilaMiembro {
    empresa_id: i64,
    usuario_id: i64,
    nombre_visible: String,
    rol: String,
    estado: String,
    es_propietario: bool,
    invitado_por: Option<i64>,
    aprobado_por: Option<i64>,
    aprobado_en: Option<jiff_sqlx::Timestamp>,
    ultimo_acceso_en: Option<jiff_sqlx::Timestamp>,
    creado_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaMiembro> for Miembro {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaMiembro) -> Result<Self, Self::Error> {
        Ok(Self {
            empresa: IdEmpresa::nuevo(f.empresa_id),
            usuario: IdUsuario::nuevo(f.usuario_id),
            nombre_visible: f.nombre_visible,
            rol: rol(&f.rol)?,
            estado: EstadoMiembro::desde_clave(&f.estado).ok_or_else(|| corrupto("estado de miembro"))?,
            es_propietario: f.es_propietario,
            invitado_por: f.invitado_por.map(IdUsuario::nuevo),
            aprobado_por: f.aprobado_por.map(IdUsuario::nuevo),
            aprobado_en: f.aprobado_en.map(|t| t.to_jiff()),
            ultimo_acceso_en: f.ultimo_acceso_en.map(|t| t.to_jiff()),
            creado_en: f.creado_en.to_jiff(),
        })
    }
}

const COLUMNAS_MIEMBRO: &str = "m.empresa_id, m.usuario_id, m.nombre_visible, m.rol::text AS rol, m.estado::text AS estado, \
                                m.es_propietario, m.invitado_por, m.aprobado_por, m.aprobado_en, m.ultimo_acceso_en, m.creado_en";

#[derive(sqlx::FromRow)]
struct FilaMiembroConPermisos {
    #[sqlx(flatten)]
    miembro: FilaMiembro,
    permisos: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct FilaPerfil {
    id: i64,
    nombre: String,
    descripcion: Option<String>,
    permisos: Vec<String>,
}

impl From<FilaPerfil> for Perfil {
    fn from(f: FilaPerfil) -> Self {
        Self {
            id: f.id,
            nombre: f.nombre,
            descripcion: f.descripcion,
            permisos: permisos(f.permisos),
        }
    }
}

#[derive(sqlx::FromRow)]
struct FilaInvitacion {
    id: i64,
    empresa_id: i64,
    tipo: String,
    rol: String,
    perfil_id: Option<i64>,
    nombre_sugerido: Option<String>,
    usos: i32,
    creada_por: i64,
    creada_en: jiff_sqlx::Timestamp,
    expira_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaInvitacion> for Invitacion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaInvitacion) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            empresa: IdEmpresa::nuevo(f.empresa_id),
            tipo: TipoInvitacion::desde_clave(&f.tipo).ok_or_else(|| corrupto("tipo de invitación"))?,
            rol: rol(&f.rol)?,
            perfil: f.perfil_id,
            nombre_sugerido: f.nombre_sugerido,
            usos: f.usos,
            creada_por: IdUsuario::nuevo(f.creada_por),
            creada_en: f.creada_en.to_jiff(),
            expira_en: f.expira_en.to_jiff(),
        })
    }
}

const COLUMNAS_INVITACION: &str = "id, empresa_id, tipo::text AS tipo, rol::text AS rol, perfil_id, nombre_sugerido, \
                                   usos::integer AS usos, creada_por, creada_en, expira_en";
/// Vigente: sin revocar, sin vencer y, si es personal, sin usar.
const INVITACION_VIGENTE: &str = "revocada_en IS NULL AND expira_en > $2 AND (tipo = 'abierta' OR usos = 0)";

#[async_trait]
impl RepositorioEmpresas<UnidadDeTrabajo> for EmpresasPg {
    async fn crear_empresa(
        &self,
        c: &mut UnidadDeTrabajo,
        nueva: EmpresaNueva,
    ) -> Result<IdEmpresa, ErrorPersistencia> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO empresas.empresa (nombre, nit, estado, aprobada_por, aprobada_en) \
             VALUES ($1, $2, $3::empresas.estado_empresa, $4, $5) RETURNING id",
        )
        .bind(&nueva.nombre)
        .bind(&nueva.nit)
        .bind(nueva.estado.clave())
        .bind(nueva.aprobada_por.map(IdUsuario::valor))
        .bind(nueva.aprobada_en.map(ToSqlx::to_sqlx))
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(IdEmpresa::nuevo(id))
    }

    async fn empresa(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Option<Empresa>, ErrorPersistencia> {
        let fila: Option<FilaEmpresa> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_EMPRESA} FROM empresas.empresa e WHERE e.id = $1 FOR UPDATE"
        )))
        .bind(empresa.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(TryInto::try_into).transpose()
    }

    async fn guardar_empresa(&self, c: &mut UnidadDeTrabajo, e: &Empresa) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE empresas.empresa SET nombre = $2, nit = $3, estado = $4::empresas.estado_empresa, aprobada_por = $5, \
             aprobada_en = $6, suspendida_en = $7, motivo_suspension = $8 WHERE id = $1",
        )
        .bind(e.id.valor())
        .bind(&e.nombre)
        .bind(&e.nit)
        .bind(e.estado.clave())
        .bind(e.aprobada_por.map(IdUsuario::valor))
        .bind(e.aprobada_en.map(ToSqlx::to_sqlx))
        .bind(e.suspendida_en.map(ToSqlx::to_sqlx))
        .bind(&e.motivo_suspension)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn empresas_con_uso(
        &self,
        c: &mut UnidadDeTrabajo,
    ) -> Result<Vec<EmpresaConUso>, ErrorPersistencia> {
        #[derive(sqlx::FromRow)]
        struct Fila {
            #[sqlx(flatten)]
            empresa: FilaEmpresa,
            activos: i64,
            pendientes: i64,
        }
        let filas: Vec<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_EMPRESA}, \
                    count(m.usuario_id) FILTER (WHERE m.estado = 'activo') AS activos, \
                    count(m.usuario_id) FILTER (WHERE m.estado = 'pendiente') AS pendientes \
             FROM empresas.empresa e LEFT JOIN empresas.miembro m ON m.empresa_id = e.id \
             GROUP BY e.id ORDER BY e.estado = 'pendiente' DESC, e.creado_en DESC"
        )))
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(EmpresaConUso {
                    empresa: f.empresa.try_into()?,
                    miembros_activos: f.activos,
                    miembros_pendientes: f.pendientes,
                })
            })
            .collect()
    }

    async fn crear_miembro(&self, c: &mut UnidadDeTrabajo, m: &Miembro) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "INSERT INTO empresas.miembro (empresa_id, usuario_id, nombre_visible, rol, estado, es_propietario, \
                                           invitado_por, aprobado_por, aprobado_en, creado_en) \
             VALUES ($1, $2, $3, $4::empresas.rol, $5::empresas.estado_miembro, $6, $7, $8, $9, $10)",
        )
        .bind(m.empresa.valor())
        .bind(m.usuario.valor())
        .bind(&m.nombre_visible)
        .bind(m.rol.clave())
        .bind(m.estado.clave())
        .bind(m.es_propietario)
        .bind(m.invitado_por.map(IdUsuario::valor))
        .bind(m.aprobado_por.map(IdUsuario::valor))
        .bind(m.aprobado_en.map(ToSqlx::to_sqlx))
        .bind(m.creado_en.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn miembro(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuario: IdUsuario,
    ) -> Result<Option<Miembro>, ErrorPersistencia> {
        let fila: Option<FilaMiembro> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MIEMBRO} FROM empresas.miembro m WHERE m.empresa_id = $1 AND m.usuario_id = $2 FOR UPDATE"
        )))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(TryInto::try_into).transpose()
    }

    async fn guardar_miembro(&self, c: &mut UnidadDeTrabajo, m: &Miembro) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE empresas.miembro SET nombre_visible = $3, rol = $4::empresas.rol, estado = $5::empresas.estado_miembro, \
             es_propietario = $6, invitado_por = $7, aprobado_por = $8, aprobado_en = $9 \
             WHERE empresa_id = $1 AND usuario_id = $2",
        )
        .bind(m.empresa.valor())
        .bind(m.usuario.valor())
        .bind(&m.nombre_visible)
        .bind(m.rol.clave())
        .bind(m.estado.clave())
        .bind(m.es_propietario)
        .bind(m.invitado_por.map(IdUsuario::valor))
        .bind(m.aprobado_por.map(IdUsuario::valor))
        .bind(m.aprobado_en.map(ToSqlx::to_sqlx))
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn miembros(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<(Miembro, Vec<Permiso>)>, ErrorPersistencia> {
        let filas: Vec<FilaMiembroConPermisos> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MIEMBRO}, \
                    coalesce(array_agg(p.permiso::text ORDER BY p.permiso) FILTER (WHERE p.permiso IS NOT NULL), '{{}}') AS permisos \
             FROM empresas.miembro m \
             LEFT JOIN empresas.miembro_permiso p ON p.empresa_id = m.empresa_id AND p.usuario_id = m.usuario_id \
             WHERE m.empresa_id = $1 AND m.estado <> 'retirado' \
             GROUP BY m.empresa_id, m.usuario_id \
             ORDER BY m.estado = 'pendiente' DESC, nucleo.normalizar(m.nombre_visible)"
        )))
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|f| Ok((f.miembro.try_into()?, permisos(f.permisos))))
            .collect()
    }

    async fn administradores(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT usuario_id FROM empresas.miembro \
             WHERE empresa_id = $1 AND rol = 'administrador' AND estado = 'activo' ORDER BY usuario_id",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(ids.into_iter().map(IdUsuario::nuevo).collect())
    }

    async fn permisos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuario: IdUsuario,
    ) -> Result<Vec<Permiso>, ErrorPersistencia> {
        let claves: Vec<String> = sqlx::query_scalar(
            "SELECT permiso::text FROM empresas.miembro_permiso WHERE empresa_id = $1 AND usuario_id = $2 ORDER BY permiso",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(permisos(claves))
    }

    async fn reemplazar_permisos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        lista: &[Permiso],
        otorgado_por: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("DELETE FROM empresas.miembro_permiso WHERE empresa_id = $1 AND usuario_id = $2")
            .bind(empresa.valor())
            .bind(usuario.valor())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        sqlx::query(
            "INSERT INTO empresas.miembro_permiso (empresa_id, usuario_id, permiso, otorgado_por) \
             SELECT $1, $2, p::empresas.permiso, $4 FROM unnest($3::text[]) AS p",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(claves(lista))
        .bind(otorgado_por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn otras_membresias(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: IdUsuario,
        excepto: IdEmpresa,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "SELECT count(*) FROM empresas.miembro WHERE usuario_id = $1 AND empresa_id <> $2 AND estado <> 'retirado'",
        )
        .bind(usuario.valor())
        .bind(excepto.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn actor(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Option<Entrada>, ErrorPersistencia> {
        #[derive(sqlx::FromRow)]
        struct Fila {
            rol: String,
            es_propietario: bool,
            ultimo_acceso_en: Option<jiff_sqlx::Timestamp>,
            permisos: Vec<String>,
            en_pausa_hasta: Option<jiff_sqlx::Timestamp>,
        }
        // EMP-21 · La pausa en curso, con el índice de `pausa_sin_cruce_ex`; solo detiene a quien confirma.
        let fila: Option<Fila> = sqlx::query_as(
            "SELECT m.rol::text AS rol, m.es_propietario, m.ultimo_acceso_en, \
                    coalesce(array_agg(p.permiso::text) FILTER (WHERE p.permiso IS NOT NULL), '{}') AS permisos, \
                    (SELECT max(pa.fin) FROM empresas.pausa pa \
                     WHERE m.rol = 'confirmador' AND pa.empresa_id = m.empresa_id AND pa.usuario_id = m.usuario_id \
                       AND tstzrange(pa.inicio, pa.fin) @> $3::timestamptz) AS en_pausa_hasta \
             FROM empresas.miembro m \
             JOIN empresas.empresa e ON e.id = m.empresa_id \
             LEFT JOIN empresas.miembro_permiso p ON p.empresa_id = m.empresa_id AND p.usuario_id = m.usuario_id \
             WHERE m.empresa_id = $1 AND m.usuario_id = $2 AND m.estado = 'activo' AND e.estado = 'activa' \
             GROUP BY m.empresa_id, m.usuario_id",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(ahora.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        let Some(fila) = fila else {
            return Ok(None);
        };
        let anotar = fila
            .ultimo_acceso_en
            .is_none_or(|t| ahora.duration_since(t.to_jiff()) >= INTERVALO_ULTIMO_ACCESO);
        if anotar {
            sqlx::query(
                "UPDATE empresas.miembro SET ultimo_acceso_en = $3 WHERE empresa_id = $1 AND usuario_id = $2",
            )
            .bind(empresa.valor())
            .bind(usuario.valor())
            .bind(ahora.to_sqlx())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        }
        Ok(Some(Entrada {
            actor: ActorDeEmpresa::nuevo(
                empresa,
                usuario,
                rol(&fila.rol)?,
                fila.es_propietario,
                permisos(fila.permisos),
            ),
            en_pausa_hasta: fila.en_pausa_hasta.map(|t| t.to_jiff()),
        }))
    }

    async fn empresas_de(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Vec<MiEmpresa>, ErrorPersistencia> {
        #[derive(sqlx::FromRow)]
        struct Fila {
            id: i64,
            nombre: String,
            estado_empresa: String,
            estado_miembro: String,
            rol: String,
            es_propietario: bool,
            permisos: Vec<String>,
            motivo_suspension: Option<String>,
            pausa_inicio: Option<jiff_sqlx::Timestamp>,
            pausa_fin: Option<jiff_sqlx::Timestamp>,
        }
        // La persona ve sus propias membresías, sus propios permisos y sus propias pausas (políticas `por_empresa`
        // de miembro, `propios` de miembro_permiso y `propias` de pausa), en todas sus empresas.
        let filas: Vec<Fila> = sqlx::query_as(
            "SELECT e.id, e.nombre, e.estado::text AS estado_empresa, m.estado::text AS estado_miembro, \
                    m.rol::text AS rol, m.es_propietario, \
                    coalesce(array_agg(p.permiso::text ORDER BY p.permiso) FILTER (WHERE p.permiso IS NOT NULL), '{}') AS permisos, \
                    CASE WHEN e.estado = 'suspendida' THEN e.motivo_suspension END AS motivo_suspension, \
                    pa.inicio AS pausa_inicio, pa.fin AS pausa_fin \
             FROM empresas.miembro m JOIN empresas.empresa e ON e.id = m.empresa_id \
             LEFT JOIN empresas.miembro_permiso p ON p.empresa_id = m.empresa_id AND p.usuario_id = m.usuario_id \
             LEFT JOIN LATERAL ( \
               SELECT x.inicio, x.fin FROM empresas.pausa x \
               WHERE m.rol = 'confirmador' AND x.empresa_id = m.empresa_id AND x.usuario_id = m.usuario_id \
                 AND x.fin > $2 \
               ORDER BY x.inicio LIMIT 1) pa ON true \
             WHERE m.usuario_id = $1 \
             GROUP BY e.id, m.empresa_id, m.usuario_id, pa.inicio, pa.fin \
             ORDER BY nucleo.normalizar(e.nombre)",
        )
        .bind(usuario.valor())
        .bind(ahora.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(MiEmpresa {
                    id: IdEmpresa::nuevo(f.id),
                    nombre: f.nombre,
                    estado_empresa: EstadoEmpresa::desde_clave(&f.estado_empresa)
                        .ok_or_else(|| corrupto("estado de empresa"))?,
                    estado_miembro: EstadoMiembro::desde_clave(&f.estado_miembro)
                        .ok_or_else(|| corrupto("estado de miembro"))?,
                    rol: rol(&f.rol)?,
                    es_propietario: f.es_propietario,
                    permisos: permisos(f.permisos),
                    motivo_suspension: f.motivo_suspension,
                    pausa: f
                        .pausa_inicio
                        .zip(f.pausa_fin)
                        .map(|(i, f)| (i.to_jiff(), f.to_jiff())),
                })
            })
            .collect()
    }

    async fn zona(&self, c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia> {
        configuracion::api::zona_horaria(c, empresa).await
    }

    async fn pausas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ahora: Timestamp,
    ) -> Result<Vec<Pausa>, ErrorPersistencia> {
        let filas: Vec<FilaPausa> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{CONSULTA_PAUSAS} WHERE pa.empresa_id = $1 AND pa.fin > $2 \
             ORDER BY pa.inicio, nucleo.normalizar(m.nombre_visible), pa.id"
        )))
        .bind(empresa.valor())
        .bind(ahora.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn pausas_que_se_cruzan(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
        inicio: Timestamp,
        fin: Timestamp,
    ) -> Result<Vec<Pausa>, ErrorPersistencia> {
        let ids: Vec<i64> = usuarios.iter().map(|u| u.valor()).collect();
        let filas: Vec<FilaPausa> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{CONSULTA_PAUSAS} WHERE pa.empresa_id = $1 AND pa.usuario_id = ANY($2) \
               AND tstzrange(pa.inicio, pa.fin) && tstzrange($3, $4) \
             ORDER BY nucleo.normalizar(m.nombre_visible), pa.inicio"
        )))
        .bind(empresa.valor())
        .bind(ids)
        .bind(inicio.to_sqlx())
        .bind(fin.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn crear_pausa(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        (inicio, fin): (Timestamp, Timestamp),
        por: IdUsuario,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO empresas.pausa (empresa_id, usuario_id, inicio, fin, creada_por) \
             VALUES ($1, $2, $3, $4, $5) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(inicio.to_sqlx())
        .bind(fin.to_sqlx())
        .bind(por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn borrar_pausa(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pausa: i64,
        ahora: Timestamp,
    ) -> Result<Option<Pausa>, ErrorPersistencia> {
        let fila: Option<FilaPausa> = sqlx::query_as(
            "WITH borrada AS ( \
               DELETE FROM empresas.pausa WHERE empresa_id = $1 AND id = $2 AND fin > $3 \
               RETURNING id, empresa_id, usuario_id, inicio, fin, creada_por) \
             SELECT pa.id, pa.usuario_id, m.nombre_visible AS nombre, pa.inicio, pa.fin, pa.creada_por \
             FROM borrada pa JOIN empresas.miembro m ON m.empresa_id = pa.empresa_id AND m.usuario_id = pa.usuario_id",
        )
        .bind(empresa.valor())
        .bind(pausa)
        .bind(ahora.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn perfiles(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Perfil>, ErrorPersistencia> {
        let filas: Vec<FilaPerfil> = sqlx::query_as(
            "SELECT id, nombre, descripcion, permisos::text[] AS permisos FROM empresas.perfil \
             WHERE empresa_id = $1 ORDER BY nucleo.normalizar(nombre)",
        )
        .bind(empresa.valor())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn perfil(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        perfil: i64,
    ) -> Result<Option<Perfil>, ErrorPersistencia> {
        let fila: Option<FilaPerfil> = sqlx::query_as(
            "SELECT id, nombre, descripcion, permisos::text[] AS permisos FROM empresas.perfil \
             WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(perfil)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn crear_perfil(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        p: &Perfil,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO empresas.perfil (empresa_id, nombre, descripcion, permisos) \
             VALUES ($1, $2, $3, $4::text[]::empresas.permiso[]) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&p.nombre)
        .bind(&p.descripcion)
        .bind(claves(&p.permisos))
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn guardar_perfil(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        p: &Perfil,
    ) -> Result<bool, ErrorPersistencia> {
        let r = sqlx::query(
            "UPDATE empresas.perfil SET nombre = $3, descripcion = $4, permisos = $5::text[]::empresas.permiso[] \
             WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(p.id)
        .bind(&p.nombre)
        .bind(&p.descripcion)
        .bind(claves(&p.permisos))
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() == 1)
    }

    async fn borrar_perfil(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        perfil: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let r = sqlx::query("DELETE FROM empresas.perfil WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(perfil)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() == 1)
    }

    async fn crear_invitacion(
        &self,
        c: &mut UnidadDeTrabajo,
        n: InvitacionNueva,
    ) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO empresas.invitacion (empresa_id, tipo, token_hash, rol, perfil_id, nombre_sugerido, creada_por, creada_en, expira_en) \
             VALUES ($1, $2::empresas.tipo_invitacion, $3, $4::empresas.rol, $5, $6, $7, $8, $9) RETURNING id",
        )
        .bind(n.empresa.valor())
        .bind(n.tipo.clave())
        .bind(n.huella.as_slice())
        .bind(n.rol.clave())
        .bind(n.perfil)
        .bind(&n.nombre_sugerido)
        .bind(n.creada_por.valor())
        .bind(n.creada_en.to_sqlx())
        .bind(n.expira_en.to_sqlx())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn invitaciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ahora: Timestamp,
    ) -> Result<Vec<Invitacion>, ErrorPersistencia> {
        let filas: Vec<FilaInvitacion> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_INVITACION} FROM empresas.invitacion \
             WHERE empresa_id = $1 AND {INVITACION_VIGENTE} ORDER BY creada_en DESC"
        )))
        .bind(empresa.valor())
        .bind(ahora.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(TryInto::try_into).collect()
    }

    async fn invitacion_por_huella(
        &self,
        c: &mut UnidadDeTrabajo,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<Invitacion>, ErrorPersistencia> {
        let fila: Option<FilaInvitacion> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_INVITACION} FROM empresas.invitacion \
             WHERE token_hash = $1 AND {INVITACION_VIGENTE} FOR UPDATE"
        )))
        .bind(huella.as_slice())
        .bind(ahora.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(TryInto::try_into).transpose()
    }

    async fn usar_invitacion(
        &self,
        c: &mut UnidadDeTrabajo,
        invitacion: i64,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("UPDATE empresas.invitacion SET usos = usos + 1 WHERE id = $1")
            .bind(invitacion)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn revocar_invitacion(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        invitacion: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let r = sqlx::query(
            "UPDATE empresas.invitacion SET revocada_en = $3 WHERE empresa_id = $1 AND id = $2 AND revocada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(invitacion)
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() == 1)
    }

    async fn revocar_abierta(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE empresas.invitacion SET revocada_en = $2 WHERE empresa_id = $1 AND tipo = 'abierta' AND revocada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }
}
