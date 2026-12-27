//! Entorno de las pruebas de integración: una base nueva con todas las migraciones, la aplicación
//! completa (enrutador real, *middleware* de acceso y rol `notiasis_app` con RLS) y atajos para pedir.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::sync::Arc;

use app::composicion::{self, Composicion, modulo_empresas};
use app::enrutador;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use identidad::ModuloIdentidad;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use nucleo::{Alcance, IdEmpresa, Reloj, Telefono};
use pedidos::api::{Fuente, LineaRecibida, PedidoRecibido, Registro};
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::base_datos::pruebas::BaseDePrueba;
use plataforma::configuracion::ConfiguracionApi;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const CLAVE: &str = "clave.Prueba1";
/// La clave de los tokens de Dropi de las pruebas (32 bytes en base64).
pub const CLAVE_CIFRADO: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

pub struct Entorno {
    pub base: BaseDePrueba,
    pub app: Router,
    pub composicion: Composicion,
}

/// Respuesta de una petición.
#[derive(Debug)]
pub struct Respuesta {
    pub estado: StatusCode,
    pub cabeceras: HeaderMap,
    pub cuerpo: Value,
}

impl Respuesta {
    /// El token de la cookie de sesión que dejó la respuesta.
    pub fn cookie(&self) -> String {
        let valor = self.cabeceras[header::SET_COOKIE].to_str().unwrap();
        valor.split(';').next().unwrap().to_owned()
    }

    pub fn codigo(&self) -> &str {
        self.cuerpo["codigo"].as_str().unwrap_or_default()
    }
}

/// Una persona con sesión y, si tiene, la empresa con la que trabaja.
#[derive(Debug, Clone)]
pub struct Persona {
    pub id: i64,
    pub cookie: String,
    pub empresa: Option<i64>,
}

fn le16(b: &[u8], i: usize) -> usize {
    usize::from(u16::from_le_bytes([b[i], b[i + 1]]))
}

fn le32(b: &[u8], i: usize) -> usize {
    usize::try_from(u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])).unwrap()
}

/// EMP-19 · Los archivos de un ZIP, leídos por su directorio central como lo hace un programa de archivos
/// comprimidos: su nombre y su contenido (descomprimido y con el CRC verificado), en orden.
pub fn leer_zip(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let fin = b.len() - 22;
    assert_eq!(le32(b, fin), 0x0605_4b50, "sin el fin del directorio central");
    let (entradas, inicio) = (le16(b, fin + 10), le32(b, fin + 16));
    let mut i = inicio;
    let mut archivos = Vec::new();
    for _ in 0..entradas {
        assert_eq!(le32(b, i), 0x0201_4b50);
        let (metodo, crc, comprimido) = (le16(b, i + 10), le32(b, i + 16), le32(b, i + 20));
        let (largo_nombre, local) = (le16(b, i + 28), le32(b, i + 42));
        let nombre = String::from_utf8(b[i + 46..i + 46 + largo_nombre].to_vec()).unwrap();
        assert_eq!(le32(b, local), 0x0403_4b50, "{nombre}");
        let datos = local + 30 + le16(b, local + 26) + le16(b, local + 28);
        let crudo = &b[datos..datos + comprimido];
        let contenido = match metodo {
            8 => {
                let mut salida = Vec::new();
                flate2::read::DeflateDecoder::new(crudo)
                    .read_to_end(&mut salida)
                    .unwrap();
                salida
            }
            0 => crudo.to_vec(),
            otro => panic!("{nombre}: método {otro}"),
        };
        let mut suma = flate2::Crc::new();
        suma.update(&contenido);
        assert_eq!(usize::try_from(suma.sum()).unwrap(), crc, "{nombre}");
        archivos.push((nombre, contenido));
        i += 46 + largo_nombre + le16(b, i + 30) + le16(b, i + 32);
    }
    archivos
}

/// Los archivos de las pruebas, en una carpeta temporal por proceso (cada empresa en la suya).
pub fn carpeta_de_archivos() -> String {
    std::env::temp_dir()
        .join(format!("notiasis-pruebas-archivos-{}", std::process::id()))
        .to_string_lossy()
        .into_owned()
}

impl Entorno {
    pub async fn nuevo() -> Self {
        Self::armar(None).await
    }

    /// Como [`Entorno::nuevo`], pero `dropi` usa `reloj` (el mismo que el worker y el simulador de la prueba).
    pub async fn con_reloj_de_dropi(reloj: Arc<dyn Reloj>) -> Self {
        Self::armar(Some(reloj)).await
    }

    async fn armar(reloj_de_dropi: Option<Arc<dyn Reloj>>) -> Self {
        let base = BaseDePrueba::crear(&app::migraciones::origenes()).await;
        let configuracion = ConfiguracionApi::desde(|clave| match clave {
            "NOTIASIS_ENTORNO" => Some("desarrollo".into()),
            "DATABASE_URL" => Some("postgres://sin-uso@localhost/sin-uso".into()),
            "NOTIASIS_URL_PUBLICA" => Some("http://localhost:8000".into()),
            "NOTIASIS_CLAVE_CIFRADO" => Some(CLAVE_CIFRADO.into()),
            "NOTIASIS_DIRECTORIO_ARCHIVOS" => Some(carpeta_de_archivos()),
            _ => None,
        })
        .unwrap();
        let central = notificaciones::CentralDeEventos::iniciar(base.app.clone());
        let mut composicion = Composicion::nueva(base.app.clone(), &configuracion, central).unwrap();
        if let Some(reloj) = reloj_de_dropi {
            let cifrador = composicion::cifrador(&configuracion.dropi).unwrap();
            composicion.dropi = dropi::ModuloDropi::nuevo(base.app.clone(), cifrador, reloj);
        }
        let app = enrutador::construir(&composicion);
        Self {
            base,
            app,
            composicion,
        }
    }

    pub async fn pedir(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        quien: Option<&Persona>,
    ) -> Respuesta {
        let empresa = quien.and_then(|p| p.empresa);
        self.pedir_con(metodo, ruta, cuerpo, quien.map(|p| p.cookie.as_str()), empresa)
            .await
    }

    pub async fn pedir_con(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        cookie: Option<&str>,
        empresa: Option<i64>,
    ) -> Respuesta {
        self.pedir_con_tienda(metodo, ruta, cuerpo, cookie, empresa, None)
            .await
    }

    /// Como [`Entorno::pedir`], con la tienda de trabajo en `X-Notiasis-Tienda` (como la manda la pantalla).
    pub async fn pedir_en_tienda(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        quien: &Persona,
        tienda: &str,
    ) -> Respuesta {
        self.pedir_con_tienda(
            metodo,
            ruta,
            cuerpo,
            Some(quien.cookie.as_str()),
            quien.empresa,
            Some(tienda),
        )
        .await
    }

    async fn pedir_con_tienda(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        cookie: Option<&str>,
        empresa: Option<i64>,
        tienda: Option<&str>,
    ) -> Respuesta {
        let mut peticion = Request::builder().method(metodo).uri(ruta);
        if let Some(cookie) = cookie {
            peticion = peticion.header(header::COOKIE, cookie);
        }
        if let Some(empresa) = empresa {
            peticion = peticion.header("x-notiasis-empresa", empresa.to_string());
        }
        if let Some(tienda) = tienda {
            peticion = peticion.header("x-notiasis-tienda", tienda);
        }
        let cuerpo = match cuerpo {
            Some(json) => {
                peticion = peticion.header(header::CONTENT_TYPE, "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let respuesta = self
            .app
            .clone()
            .oneshot(peticion.body(cuerpo).unwrap())
            .await
            .unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        Respuesta {
            estado: partes.status,
            cabeceras: partes.headers,
            cuerpo: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// Sube un archivo crudo (`POST /api/v1/archivos?nombre=`) como lo hace la pantalla.
    pub async fn subir(&self, nombre: &str, contenido: Vec<u8>, quien: &Persona) -> Respuesta {
        let mut peticion = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/archivos?nombre={nombre}"))
            .header(header::COOKIE, &quien.cookie)
            .header(header::CONTENT_TYPE, "application/octet-stream");
        if let Some(empresa) = quien.empresa {
            peticion = peticion.header("x-notiasis-empresa", empresa.to_string());
        }
        let respuesta = self
            .app
            .clone()
            .oneshot(peticion.body(Body::from(contenido)).unwrap())
            .await
            .unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        Respuesta {
            estado: partes.status,
            cabeceras: partes.headers,
            cuerpo: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// Abre un enlace sin sesión (como un `<img src>` o el visor de PDF): el estado, las cabeceras y los bytes.
    pub async fn abrir(&self, url: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let peticion = Request::builder()
            .method(Method::GET)
            .uri(url)
            .body(Body::empty())
            .unwrap();
        let respuesta = self.app.clone().oneshot(peticion).await.unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        (partes.status, partes.headers, bytes.to_vec())
    }

    /// Descarga un archivo de la API con la sesión y la empresa de la persona: el estado, las cabeceras y los
    /// bytes.
    pub async fn descargar(&self, ruta: &str, quien: &Persona) -> (StatusCode, HeaderMap, Vec<u8>) {
        self.descargar_de(ruta, quien, None).await
    }

    /// Como [`Entorno::descargar`], con una tienda de trabajo (`X-Notiasis-Tienda`) si se da.
    pub async fn descargar_de(
        &self,
        ruta: &str,
        quien: &Persona,
        tienda: Option<&str>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut peticion = Request::builder()
            .method(Method::GET)
            .uri(ruta)
            .header(header::COOKIE, &quien.cookie);
        if let Some(empresa) = quien.empresa {
            peticion = peticion.header("x-notiasis-empresa", empresa.to_string());
        }
        if let Some(tienda) = tienda {
            peticion = peticion.header("x-notiasis-tienda", tienda);
        }
        let respuesta = self
            .app
            .clone()
            .oneshot(peticion.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        (partes.status, partes.headers, bytes.to_vec())
    }

    /// Como [`Entorno::descargar`], con `POST` y un cuerpo JSON (una descarga con filtros que no caben en la URL).
    pub async fn descargar_con(
        &self,
        ruta: &str,
        cuerpo: Value,
        quien: &Persona,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut peticion = Request::builder()
            .method(Method::POST)
            .uri(ruta)
            .header(header::COOKIE, &quien.cookie)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(empresa) = quien.empresa {
            peticion = peticion.header("x-notiasis-empresa", empresa.to_string());
        }
        let respuesta = self
            .app
            .clone()
            .oneshot(peticion.body(Body::from(cuerpo.to_string())).unwrap())
            .await
            .unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        (partes.status, partes.headers, bytes.to_vec())
    }

    /// El ID del perfil «Confirmador» de la empresa (el que trae `gestionar_pedidos`).
    pub async fn perfil_confirmador(&self, administrador: &Persona) -> i64 {
        let perfiles = self
            .pedir(Method::GET, "/api/v1/perfiles", None, Some(administrador))
            .await
            .cuerpo;
        perfiles
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["nombre"] == "Confirmador")
            .and_then(|p| p["id"].as_i64())
            .unwrap()
    }

    /// El ID de un pedido por su número en el origen.
    pub async fn id_del_pedido(&self, id_externo: i64, quien: &Persona) -> i64 {
        let r = self
            .pedir(
                Method::GET,
                &format!("/api/v1/pedidos?q={id_externo}"),
                None,
                Some(quien),
            )
            .await;
        r.cuerpo["pedidos"][0]["id"]
            .as_i64()
            .unwrap_or_else(|| panic!("{:?}", r.cuerpo))
    }

    /// Activa una cuenta con su enlace y devuelve la cookie de la sesión que abre.
    pub async fn activar(&self, codigo: &str) -> String {
        let r = self
            .pedir(
                Method::POST,
                "/api/v1/auth/enlace",
                Some(json!({ "codigo": codigo, "contrasena": CLAVE })),
                None,
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cookie()
    }

    pub async fn entrar(&self, usuario: &str, contrasena: &str) -> Respuesta {
        self.pedir(
            Method::POST,
            "/api/v1/auth/sesion",
            Some(json!({ "usuario": usuario, "contrasena": contrasena })),
            None,
        )
        .await
    }

    /// Un superadministrador con sesión.
    pub async fn superadministrador(&self, usuario: &str) -> Persona {
        let enlace = ModuloIdentidad::nuevo(self.base.app.clone())
            .crear_superadministrador(usuario, "Operación")
            .await
            .unwrap()
            .unwrap();
        let cookie = self.activar(&enlace.codigo).await;
        let yo = self
            .pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(&cookie), None)
            .await;
        Persona {
            id: yo.cuerpo["id"].as_i64().unwrap(),
            cookie,
            empresa: None,
        }
    }

    /// Una empresa activa con su propietario (cuenta nueva), con sesión y trabajando en ella.
    pub async fn empresa_con_propietario(&self, empresa: &str, usuario: &str) -> Persona {
        let identidad = ModuloIdentidad::nuevo(self.base.app.clone());
        let (id, enlace) = modulo_empresas(self.base.app.clone(), &identidad)
            .crear_desde_consola(empresa, None, usuario, Some(&format!("Dueño de {empresa}")))
            .await
            .unwrap();
        let cookie = self.activar(&enlace.unwrap().codigo).await;
        let yo = self
            .pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(&cookie), None)
            .await;
        Persona {
            id: yo.cuerpo["id"].as_i64().unwrap(),
            cookie,
            empresa: Some(id.valor()),
        }
    }

    /// Invita a una persona nueva (invitación personal con el perfil indicado) y la deja con sesión.
    pub async fn invitar(
        &self,
        administrador: &Persona,
        usuario: &str,
        rol: &str,
        perfil: Option<i64>,
    ) -> Persona {
        let r = self
            .pedir(
                Method::POST,
                "/api/v1/invitaciones",
                Some(json!({ "tipo": "personal", "rol": rol, "perfil": perfil })),
                Some(administrador),
            )
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        let codigo = r.cuerpo["codigo"].as_str().unwrap().to_owned();
        let persona =
            json!({ "usuario": usuario, "nombre": format!("Persona {usuario}"), "contrasena": CLAVE });
        let r = self
            .pedir(
                Method::POST,
                "/api/v1/registro/invitacion",
                Some(json!({ "codigo": codigo, "persona": persona })),
                None,
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        let empresa = r.cuerpo["empresa_id"].as_i64();
        let r = self.entrar(usuario, CLAVE).await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        Persona {
            id: r.cuerpo["id"].as_i64().unwrap(),
            cookie: r.cookie(),
            empresa,
        }
    }

    pub async fn terminar(self) {
        self.base.eliminar().await;
    }
}

// ---------------------------------------------------------------------------------------------------
// Pedidos como los registra la sincronización con Dropi
// ---------------------------------------------------------------------------------------------------

impl Entorno {
    /// Una transacción del worker para una empresa (alcance de sistema).
    pub async fn como_sistema(&self, empresa: i64) -> UnidadDeTrabajo {
        let empresa = IdEmpresa::nuevo(empresa);
        UnidadDeTrabajo::iniciar(&self.base.app, Alcance::Sistema { empresa })
            .await
            .unwrap()
    }

    /// Una fuente de pedidos de Colombia (la que crea `dropi` al conectar una cuenta).
    pub async fn fuente(&self, empresa: i64, nombre: &str) -> Fuente {
        let mut c = self.como_sistema(empresa).await;
        let empresa = IdEmpresa::nuevo(empresa);
        let id = pedidos::api::crear_fuente(&mut c, empresa, nombre, "CO")
            .await
            .unwrap();
        c.confirmar().await.unwrap();
        Fuente {
            empresa,
            id,
            moneda: "COP".into(),
            zona: TimeZone::get("America/Bogota").unwrap(),
        }
    }

    /// Registra una página de pedidos, como la sincronización.
    pub async fn registrar(&self, fuente: &Fuente, pedidos: &[PedidoRecibido]) -> Registro {
        let mut c = self.como_sistema(fuente.empresa.valor()).await;
        let registro = pedidos::api::registrar(
            &mut c,
            fuente,
            pedidos,
            Timestamp::now(),
            &app::reacciones::AlCambiarEstadoApp,
        )
        .await
        .unwrap();
        c.confirmar().await.unwrap();
        registro
    }
}

/// Un pedido pendiente de confirmar como llega de Dropi (ya traducido): creado el 1 de diciembre de 2026 a
/// las 10:00 de Bogotá, de Laura Gómez en Medellín, con 2 cremas.
pub fn pedido_recibido(id_externo: i64) -> PedidoRecibido {
    PedidoRecibido {
        id_externo,
        creado_en: "2026-12-01T15:00:00Z".parse().unwrap(),
        actualizado_en: None,
        estado_desde: None,
        estado: "PENDIENTE CONFIRMACION".into(),
        nombre_cliente: "Laura Gómez".into(),
        telefono: "300 111 2233".into(),
        celular: Telefono::guardado("573001112233"),
        departamento: "ANTIOQUIA".into(),
        ciudad: "MEDELLIN".into(),
        direccion: "Calle 10 # 20-30".into(),
        transportadora: "COORDINADORA".into(),
        guia: None,
        total: 99_000,
        flete: 0,
        tienda: Some("Tienda Notiasis".into()),
        notas: None,
        novedad: None,
        con_recaudo: None,
        dinero: None,
        soluciona_novedad: false,
        historial: None,
        lineas: vec![LineaRecibida {
            producto_id_externo: Some(555),
            nombre: "Crema facial".into(),
            cantidad: 2,
            costo: None,
            costo_del_pedido: false,
        }],
    }
}
