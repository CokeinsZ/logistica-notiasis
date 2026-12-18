//! Casos de uso con dobles en memoria: permisos, validaciones, concurrencia, auditoría y avisos en
//! vivo. Lo que resuelve la base (reconocer municipios, la RLS, que un error no deje nada guardado) lo
//! prueban `crates/app/tests/envios.rs` y la matriz de acceso.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol, SesionActiva};
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, SinTransaccion};

use super::puertos::*;
use super::{
    CasosDeUso, CiudadEscrita, ErrorEnvios, PropuestaOmitida, PropuestasAgregadas, RevisionDeOficinas,
    TransportadorasConVersion,
};
use crate::dominio::{
    DatosOficina, DatosRecomendacion, DatosTransportadora, DatosTransportadorasDeEmpresa, IdTransportadora,
    OficinaParaContar, Pais, ProductosEscritos, PropuestaContada, Transportadora,
};
use crate::pruebas::normalizar;

// ---------------------------------------------------------------------------------------------------
// Dobles
// ---------------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Memoria {
    transportadoras: Mutex<Vec<Transportadora>>,
    municipios: Mutex<Vec<(Pais, MunicipioResumen)>>,
    alias_municipios: Mutex<Vec<AliasMunicipio>>,
    recomendaciones: Mutex<Vec<(IdEmpresa, Recomendacion)>>,
    oficinas: Mutex<Vec<(IdEmpresa, Oficina)>>,
    /// La lista de cada empresa, con la nota.
    de_empresa: Mutex<Vec<(IdEmpresa, IdTransportadora, Option<String>)>>,
    /// El catálogo de productos de cada empresa.
    productos: Mutex<Vec<(IdEmpresa, ProductoResumen)>>,
    /// ENV-09 · Las direcciones de los pedidos de cada empresa y las propuestas guardadas.
    direcciones: Mutex<Vec<(IdEmpresa, DireccionDePedidos)>>,
    propuestas: Mutex<Vec<(IdEmpresa, PropuestaDeOficina)>>,
    siguiente_id: Mutex<i64>,
}

fn duplicado(restriccion: &str) -> ErrorPersistencia {
    ErrorPersistencia::Duplicado {
        restriccion: restriccion.into(),
    }
}

impl Memoria {
    /// Colombia con cinco transportadoras y cinco municipios (dos Granada: no se reconocen sin
    /// departamento).
    fn con_catalogo() -> Self {
        let memoria = Self::default();
        let co = Pais::inicial();
        *memoria.transportadoras.lock().unwrap() =
            ["TCC", "Envía", "Coordinadora", "Interrapidísimo", "Veloces"]
                .iter()
                .zip(1..)
                .map(|(nombre, id)| Transportadora {
                    id: IdTransportadora::nuevo(id),
                    pais: co.clone(),
                    nombre: (*nombre).into(),
                    url_rastreo: None,
                    activa: true,
                    alias: if *nombre == "Interrapidísimo" {
                        vec!["inter rapidisimo".into()]
                    } else {
                        Vec::new()
                    },
                })
                .collect();
        *memoria.municipios.lock().unwrap() = [
            (1, "05001", "Medellín", "Antioquia"),
            (2, "05088", "Bello", "Antioquia"),
            (3, "05313", "Granada", "Antioquia"),
            (4, "50313", "Granada", "Meta"),
            (5, "11001", "Bogotá, D.C.", "Bogotá, D.C."),
        ]
        .into_iter()
        .map(|(id, codigo, nombre, departamento)| {
            (
                co.clone(),
                MunicipioResumen {
                    id,
                    codigo: codigo.into(),
                    nombre: nombre.into(),
                    departamento: departamento.into(),
                },
            )
        })
        .collect();
        memoria
    }

    fn nuevo_id(&self) -> i64 {
        let mut siguiente = self.siguiente_id.lock().unwrap();
        *siguiente += 1;
        *siguiente
    }

    fn resumen(&self, id: IdTransportadora) -> TransportadoraResumen {
        let lista = self.transportadoras.lock().unwrap();
        let t = lista.iter().find(|t| t.id == id).unwrap();
        TransportadoraResumen {
            id: t.id.valor(),
            nombre: t.nombre.clone(),
            de_la_empresa: true,
        }
    }

    /// Como el `EXISTS` de la consulta: si está en la lista de la empresa al leerla.
    fn al_dia(&self, empresa: IdEmpresa, mut t: TransportadoraResumen) -> TransportadoraResumen {
        t.de_la_empresa = self
            .de_empresa
            .lock()
            .unwrap()
            .iter()
            .any(|(e, id, _)| *e == empresa && id.valor() == t.id);
        t
    }

    fn recomendacion_al_dia(&self, empresa: IdEmpresa, mut r: Recomendacion) -> Recomendacion {
        r.transportadora = r.transportadora.map(|t| self.al_dia(empresa, t));
        r.alterna = r.alterna.map(|a| self.al_dia(empresa, a));
        let catalogo = self.catalogo_de(empresa);
        for p in &mut r.por_producto {
            p.transportadora = self.al_dia(empresa, p.transportadora.clone());
            p.alterna = p.alterna.take().map(|a| self.al_dia(empresa, a));
            for producto in &mut p.productos {
                *producto = catalogo.iter().find(|x| x.id == producto.id).unwrap().clone();
            }
        }
        r
    }

    /// Los productos de la empresa, por nombre.
    fn catalogo_de(&self, empresa: IdEmpresa) -> Vec<ProductoResumen> {
        let mut lista: Vec<ProductoResumen> = self
            .productos
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, p)| p.clone())
            .collect();
        lista.sort_by_key(|p| normalizar(&p.nombre));
        lista
    }

    fn oficina_al_dia(&self, empresa: IdEmpresa, mut o: Oficina) -> Oficina {
        o.transportadora = o.transportadora.map(|t| self.al_dia(empresa, t));
        o
    }

    fn municipio_por_id(&self, id: Option<i32>) -> Option<MunicipioResumen> {
        let municipios = self.municipios.lock().unwrap();
        id.and_then(|id| {
            municipios
                .iter()
                .find(|(_, m)| m.id == id)
                .map(|(_, m)| m.clone())
        })
    }

    /// Como `envios.resolver_municipio`: alias (del departamento o de cualquiera), nombre en el
    /// departamento o nombre único en el país.
    fn resolver(&self, pais: &Pais, departamento: &str, ciudad: &str) -> Option<i32> {
        let (departamento, ciudad) = (normalizar(departamento), normalizar(ciudad));
        let por_alias = self
            .alias_municipios
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.pais == pais.codigo() && a.ciudad == ciudad)
            .filter(|a| a.departamento.is_empty() || a.departamento == departamento)
            .max_by_key(|a| a.departamento.len())
            .map(|a| a.municipio.id);
        let municipios = self.municipios.lock().unwrap();
        let con_nombre: Vec<&MunicipioResumen> = municipios
            .iter()
            .filter(|(p, m)| p == pais && normalizar(&m.nombre) == ciudad)
            .map(|(_, m)| m)
            .collect();
        let en_el_departamento = con_nombre
            .iter()
            .find(|m| !departamento.is_empty() && normalizar(&m.departamento) == departamento)
            .map(|m| m.id);
        let unico = match con_nombre.as_slice() {
            [m] => Some(m.id),
            _ => None,
        };
        por_alias.or(en_el_departamento).or(unico)
    }

    fn guardar_recomendacion(
        &self,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: &Guardado<'_, DatosRecomendacion>,
    ) -> Result<(), ErrorPersistencia> {
        let mut por_producto = Vec::new();
        for producto in self.catalogo_de(empresa) {
            let suya = g
                .datos
                .por_producto
                .iter()
                .find(|d| d.productos.contains(&producto.id));
            if let Some(d) = suya {
                RecomendacionDeProductos::juntar(
                    &mut por_producto,
                    producto,
                    self.resumen(d.transportadora),
                    d.alterna.map(|a| self.resumen(a)),
                    d.nota.clone(),
                );
            }
        }
        let nueva = Recomendacion {
            id,
            ciudad: g.datos.ciudad.clone(),
            municipio: self.municipio_por_id(g.municipio),
            transportadora: g.datos.transportadora.map(|t| self.resumen(t)),
            alterna: g.datos.alterna.map(|a| self.resumen(a)),
            nota: g.datos.nota.clone(),
            por_producto,
            version,
        };
        let mut lista = self.recomendaciones.lock().unwrap();
        let otras = lista.iter().filter(|(e, r)| *e == empresa && r.id != id);
        for (_, otra) in otras {
            if normalizar(&otra.ciudad) == normalizar(&nueva.ciudad) {
                return Err(duplicado("recomendacion_ciudad_uk"));
            }
            if g.municipio.is_some() && otra.municipio.as_ref().map(|m| m.id) == g.municipio {
                return Err(duplicado("recomendacion_municipio_uk"));
            }
        }
        lista.retain(|(_, r)| r.id != id);
        lista.push((empresa, nueva));
        Ok(())
    }

    fn guardar_oficina(
        &self,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: &Guardado<'_, DatosOficina>,
    ) -> Result<(), ErrorPersistencia> {
        let mut nueva = Oficina {
            id,
            departamento: g.datos.departamento.clone(),
            ciudad: g.datos.ciudad.clone(),
            municipio: self.municipio_por_id(g.municipio),
            direccion: g.datos.direccion.clone(),
            transportadora: g.datos.transportadora.map(|t| self.resumen(t)),
            nota: g.datos.nota.clone(),
            usos: 0,
            activa: g.datos.activa,
            version,
        };
        let llave = |o: &Oficina| {
            (
                normalizar(&o.departamento),
                normalizar(&o.ciudad),
                normalizar(&o.direccion),
            )
        };
        let mut lista = self.oficinas.lock().unwrap();
        if lista
            .iter()
            .any(|(e, o)| *e == empresa && o.id != id && llave(o) == llave(&nueva))
        {
            return Err(duplicado("oficina_uk"));
        }
        // Editar no cambia los usos (los cuenta ENV-09).
        nueva.usos = lista
            .iter()
            .find(|(e, o)| *e == empresa && o.id == id)
            .map_or(0, |(_, o)| o.usos);
        lista.retain(|(_, o)| o.id != id);
        lista.push((empresa, nueva));
        Ok(())
    }

    fn version_de_recomendacion(&self, empresa: IdEmpresa, id: i64) -> Option<i32> {
        let lista = self.recomendaciones.lock().unwrap();
        lista
            .iter()
            .find(|(e, r)| *e == empresa && r.id == id)
            .map(|(_, r)| r.version)
    }

    fn version_de_oficina(&self, empresa: IdEmpresa, id: i64) -> Option<i32> {
        let lista = self.oficinas.lock().unwrap();
        lista
            .iter()
            .find(|(e, o)| *e == empresa && o.id == id)
            .map(|(_, o)| o.version)
    }
}

#[async_trait]
impl CatalogoCompartido<()> for Memoria {
    async fn transportadoras(
        &self,
        _: &mut (),
        pais: Option<&Pais>,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorPersistencia> {
        let mut lista: Vec<Transportadora> = self
            .transportadoras
            .lock()
            .unwrap()
            .iter()
            .filter(|t| pais.is_none_or(|p| &t.pais == p) && (t.activa || incluir_inactivas))
            .cloned()
            .collect();
        lista.sort_by_key(|t| (t.pais.codigo().to_owned(), normalizar(&t.nombre)));
        Ok(lista)
    }

    async fn crear_transportadora(
        &self,
        _: &mut (),
        pais: &Pais,
        datos: &DatosTransportadora,
    ) -> Result<IdTransportadora, ErrorPersistencia> {
        let mut lista = self.transportadoras.lock().unwrap();
        let nombre = normalizar(datos.nombre.como_texto());
        if lista
            .iter()
            .any(|t| &t.pais == pais && normalizar(&t.nombre) == nombre)
        {
            return Err(duplicado("transportadora_nombre_uk"));
        }
        let id = IdTransportadora::nuevo(i16::try_from(lista.len()).unwrap() + 1);
        lista.push(Transportadora {
            id,
            pais: pais.clone(),
            nombre: datos.nombre.como_texto().into(),
            url_rastreo: datos.url_rastreo.as_ref().map(|u| u.como_texto().into()),
            activa: datos.activa,
            alias: Vec::new(),
        });
        Ok(id)
    }

    async fn editar_transportadora(
        &self,
        _: &mut (),
        id: IdTransportadora,
        datos: &DatosTransportadora,
    ) -> Result<bool, ErrorPersistencia> {
        let mut lista = self.transportadoras.lock().unwrap();
        let Some(t) = lista.iter_mut().find(|t| t.id == id) else {
            return Ok(false);
        };
        t.nombre = datos.nombre.como_texto().into();
        t.url_rastreo = datos.url_rastreo.as_ref().map(|u| u.como_texto().into());
        t.activa = datos.activa;
        Ok(true)
    }

    async fn reemplazar_alias(
        &self,
        _: &mut (),
        id: IdTransportadora,
        alias: &[String],
    ) -> Result<Vec<String>, ErrorPersistencia> {
        let mut lista = self.transportadoras.lock().unwrap();
        let pais = lista.iter().find(|t| t.id == id).unwrap().pais.clone();
        let tomado = |lista: &[Transportadora], alias: &str| {
            lista
                .iter()
                .filter(|o| o.pais == pais && o.id != id)
                .any(|o| normalizar(&o.nombre) == alias || o.alias.iter().any(|a| a == alias))
        };
        let (rechazados, aceptados): (Vec<&String>, Vec<&String>) =
            alias.iter().partition(|a| tomado(&lista, &normalizar(a)));
        let t = lista.iter_mut().find(|t| t.id == id).unwrap();
        t.alias = aceptados.iter().map(|a| normalizar(a)).collect();
        t.alias.sort();
        Ok(rechazados.into_iter().cloned().collect())
    }

    async fn buscar_municipios(
        &self,
        _: &mut (),
        pais: &Pais,
        texto: &str,
        limite: i64,
    ) -> Result<Vec<MunicipioResumen>, ErrorPersistencia> {
        let texto = normalizar(texto);
        Ok(self
            .municipios
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, m)| p == pais && normalizar(&m.nombre).contains(&texto))
            .map(|(_, m)| m.clone())
            .take(usize::try_from(limite).unwrap())
            .collect())
    }

    async fn municipio(
        &self,
        _: &mut (),
        pais: &Pais,
        id: i32,
    ) -> Result<Option<MunicipioResumen>, ErrorPersistencia> {
        Ok(self
            .municipios
            .lock()
            .unwrap()
            .iter()
            .find(|(p, m)| p == pais && m.id == id)
            .map(|(_, m)| m.clone()))
    }

    async fn resolver_municipio(
        &self,
        _: &mut (),
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<i32>, ErrorPersistencia> {
        Ok(self.resolver(pais, departamento, ciudad))
    }

    async fn alias_de_municipios(
        &self,
        _: &mut (),
        pais: &Pais,
    ) -> Result<Vec<AliasMunicipio>, ErrorPersistencia> {
        Ok(self
            .alias_municipios
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.pais == pais.codigo())
            .cloned()
            .collect())
    }

    async fn guardar_alias_municipio(
        &self,
        _: &mut (),
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
        municipio: i32,
        _por: IdUsuario,
    ) -> Result<AliasMunicipio, ErrorPersistencia> {
        let alias = AliasMunicipio {
            pais: pais.codigo().into(),
            departamento: normalizar(departamento),
            ciudad: normalizar(ciudad),
            municipio: self.municipio_por_id(Some(municipio)).unwrap(),
        };
        let mut lista = self.alias_municipios.lock().unwrap();
        lista.retain(|a| {
            (&a.pais, &a.departamento, &a.ciudad) != (&alias.pais, &alias.departamento, &alias.ciudad)
        });
        lista.push(alias.clone());
        Ok(alias)
    }

    async fn borrar_alias_municipio(
        &self,
        _: &mut (),
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<AliasMunicipio>, ErrorPersistencia> {
        let mut lista = self.alias_municipios.lock().unwrap();
        let (departamento, ciudad) = (normalizar(departamento), normalizar(ciudad));
        let posicion = lista
            .iter()
            .position(|a| a.pais == pais.codigo() && a.departamento == departamento && a.ciudad == ciudad);
        Ok(posicion.map(|i| lista.remove(i)))
    }

    async fn reconocer_ciudades(&self, _: &mut (), pais: &Pais) -> Result<u64, ErrorPersistencia> {
        let mut reconocidas = 0;
        let pendientes: Vec<(IdEmpresa, i64, String)> = self
            .recomendaciones
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, r)| r.municipio.is_none())
            .map(|(e, r)| (*e, r.id, r.ciudad.clone()))
            .collect();
        for (empresa, id, ciudad) in pendientes {
            let municipio = self.municipio_por_id(self.resolver(pais, "", &ciudad));
            let mut lista = self.recomendaciones.lock().unwrap();
            let ocupado = lista
                .iter()
                .any(|(e, r)| *e == empresa && r.municipio.is_some() && r.municipio == municipio);
            if municipio.is_some() && !ocupado {
                let (_, r) = lista.iter_mut().find(|(_, r)| r.id == id).unwrap();
                r.municipio = municipio;
                reconocidas += 1;
            }
        }
        let pendientes: Vec<(i64, String, String)> = self
            .oficinas
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, o)| o.municipio.is_none())
            .map(|(_, o)| (o.id, o.departamento.clone(), o.ciudad.clone()))
            .collect();
        for (id, departamento, ciudad) in pendientes {
            if let Some(municipio) = self.municipio_por_id(self.resolver(pais, &departamento, &ciudad)) {
                let mut lista = self.oficinas.lock().unwrap();
                let (_, o) = lista.iter_mut().find(|(_, o)| o.id == id).unwrap();
                o.municipio = Some(municipio);
                reconocidas += 1;
            }
        }
        Ok(reconocidas)
    }

    async fn ciudades_sin_reconocer(&self, _: &mut ()) -> Result<Vec<CiudadSinReconocer>, ErrorPersistencia> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl CatalogoDeProductos<()> for Memoria {
    async fn productos(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
    ) -> Result<Vec<ProductoResumen>, ErrorPersistencia> {
        Ok(self.catalogo_de(empresa))
    }
}

#[async_trait]
impl EnviosDeEmpresa<()> for Memoria {
    async fn transportadoras_de_la_empresa(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
    ) -> Result<Vec<TransportadoraDeEmpresa>, ErrorPersistencia> {
        let catalogo = self.transportadoras.lock().unwrap().clone();
        let mut lista: Vec<TransportadoraDeEmpresa> = self
            .de_empresa
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _, _)| *e == empresa)
            .map(|(_, id, nota)| {
                let t = catalogo.iter().find(|t| t.id == *id).unwrap();
                TransportadoraDeEmpresa {
                    id: id.valor(),
                    pais: t.pais.codigo().into(),
                    nombre: t.nombre.clone(),
                    activa: t.activa,
                    nota: nota.clone(),
                }
            })
            .collect();
        lista.sort_by_key(|t| (t.pais.clone(), normalizar(&t.nombre)));
        Ok(lista)
    }

    async fn guardar_transportadoras(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        datos: &DatosTransportadorasDeEmpresa,
    ) -> Result<(), ErrorPersistencia> {
        let mut lista = self.de_empresa.lock().unwrap();
        lista.retain(|(e, _, _)| *e != empresa);
        lista.extend(
            datos
                .elegidas
                .iter()
                .map(|(id, nota)| (empresa, *id, nota.clone())),
        );
        Ok(())
    }

    async fn recomendaciones(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
    ) -> Result<Vec<Recomendacion>, ErrorPersistencia> {
        let mut lista: Vec<Recomendacion> = self
            .recomendaciones
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, r)| r.clone())
            .collect();
        lista.sort_by_key(|r| normalizar(&r.ciudad));
        Ok(lista
            .into_iter()
            .map(|r| self.recomendacion_al_dia(empresa, r))
            .collect())
    }

    async fn recomendacion(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Recomendacion>, ErrorPersistencia> {
        let encontrada = self
            .recomendaciones
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == id)
            .map(|(_, r)| r.clone());
        Ok(encontrada.map(|r| self.recomendacion_al_dia(empresa, r)))
    }

    async fn crear_recomendacion(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        g: Guardado<'_, DatosRecomendacion>,
    ) -> Result<i64, ErrorPersistencia> {
        let id = self.nuevo_id();
        self.guardar_recomendacion(empresa, id, 1, &g)?;
        Ok(id)
    }

    async fn editar_recomendacion(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: Guardado<'_, DatosRecomendacion>,
    ) -> Result<bool, ErrorPersistencia> {
        if self.version_de_recomendacion(empresa, id) != Some(version) {
            return Ok(false);
        }
        self.guardar_recomendacion(empresa, id, version + 1, &g)?;
        Ok(true)
    }

    async fn borrar_recomendacion(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let mut lista = self.recomendaciones.lock().unwrap();
        let antes = lista.len();
        lista.retain(|(e, r)| !(*e == empresa && r.id == id));
        Ok(lista.len() < antes)
    }

    async fn oficinas(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        incluir_inactivas: bool,
    ) -> Result<Vec<Oficina>, ErrorPersistencia> {
        let lista: Vec<Oficina> = self
            .oficinas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, o)| *e == empresa && (o.activa || incluir_inactivas))
            .map(|(_, o)| o.clone())
            .collect();
        Ok(lista
            .into_iter()
            .map(|o| self.oficina_al_dia(empresa, o))
            .collect())
    }

    async fn oficina(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Oficina>, ErrorPersistencia> {
        let encontrada = self
            .oficinas
            .lock()
            .unwrap()
            .iter()
            .find(|(e, o)| *e == empresa && o.id == id)
            .map(|(_, o)| o.clone());
        Ok(encontrada.map(|o| self.oficina_al_dia(empresa, o)))
    }

    async fn crear_oficina(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        g: Guardado<'_, DatosOficina>,
    ) -> Result<i64, ErrorPersistencia> {
        let id = self.nuevo_id();
        self.guardar_oficina(empresa, id, 1, &g)?;
        Ok(id)
    }

    async fn editar_oficina(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        g: Guardado<'_, DatosOficina>,
    ) -> Result<bool, ErrorPersistencia> {
        if self.version_de_oficina(empresa, id) != Some(version) {
            return Ok(false);
        }
        self.guardar_oficina(empresa, id, version + 1, &g)?;
        Ok(true)
    }
}

#[async_trait]
impl DireccionesDePedidos<()> for Memoria {
    /// Como la consulta de `pedidos`: las que contienen alguna frase, sin tildes ni mayúsculas.
    async fn direcciones(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        frases: &[String],
    ) -> Result<Vec<DireccionDePedidos>, ErrorPersistencia> {
        Ok(self
            .direcciones
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, d)| {
                *e == empresa
                    && frases
                        .iter()
                        .any(|f| normalizar(&d.direccion).contains(f.as_str()))
            })
            .map(|(_, d)| d.clone())
            .collect())
    }
}

#[async_trait]
impl UsosDeOficinas<()> for Memoria {
    async fn oficinas_para_contar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
    ) -> Result<Vec<OficinaParaContar>, ErrorPersistencia> {
        Ok(self
            .oficinas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, o)| OficinaParaContar {
                id: o.id,
                municipio: o.municipio.as_ref().map(|m| m.id),
                departamento: o.departamento.clone(),
                ciudad: o.ciudad.clone(),
                direccion: o.direccion.clone(),
            })
            .collect())
    }

    async fn guardar_usos(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        usos: &[(i64, u32)],
    ) -> Result<u64, ErrorPersistencia> {
        let mut cambiadas = 0;
        for (e, o) in self.oficinas.lock().unwrap().iter_mut() {
            if let Some((_, n)) = usos.iter().find(|(id, _)| *e == empresa && *id == o.id)
                && o.usos != *n
            {
                o.usos = *n;
                cambiadas += 1;
            }
        }
        Ok(cambiadas)
    }

    async fn sumar_usos(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        oficina: i64,
        pedidos: u32,
    ) -> Result<(), ErrorPersistencia> {
        for (e, o) in self.oficinas.lock().unwrap().iter_mut() {
            if *e == empresa && o.id == oficina {
                o.usos += pedidos;
            }
        }
        Ok(())
    }

    async fn propuestas(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
    ) -> Result<Vec<PropuestaDeOficina>, ErrorPersistencia> {
        let mut lista: Vec<PropuestaDeOficina> = self
            .propuestas
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, p)| p.clone())
            .collect();
        lista.sort_by(|a, b| {
            b.pedidos
                .cmp(&a.pedidos)
                .then(b.ultimo_pedido_en.cmp(&a.ultimo_pedido_en))
                .then(a.id.cmp(&b.id))
        });
        Ok(lista
            .into_iter()
            .map(|mut p| {
                p.transportadora = p.transportadora.map(|t| self.al_dia(empresa, t));
                p
            })
            .collect())
    }

    async fn propuesta(
        &self,
        c: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<PropuestaDeOficina>, ErrorPersistencia> {
        Ok(self
            .propuestas(c, empresa)
            .await?
            .into_iter()
            .find(|p| p.id == id))
    }

    async fn guardar_propuestas(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        propuestas: &[PropuestaContada],
    ) -> Result<u64, ErrorPersistencia> {
        let mut cambiadas = 0;
        for p in propuestas {
            let datos = |id: i64, descartada: bool| PropuestaDeOficina {
                id,
                clave: p.clave.clone(),
                departamento: p.departamento.clone(),
                ciudad: p.ciudad.clone(),
                municipio: self.municipio_por_id(p.municipio),
                direccion: p.direccion.clone(),
                transportadora: p.transportadora.map(|t| self.resumen(IdTransportadora::nuevo(t))),
                pedidos: p.pedidos,
                ultimo_pedido_en: p.ultimo,
                descartada,
            };
            let ya = self
                .propuestas
                .lock()
                .unwrap()
                .iter()
                .find(|(e, g)| *e == empresa && g.clave == p.clave)
                .map(|(_, g)| g.clone());
            let nueva = match &ya {
                Some(g) => datos(g.id, g.descartada),
                None => datos(self.nuevo_id(), false),
            };
            if ya.as_ref() != Some(&nueva) {
                let mut lista = self.propuestas.lock().unwrap();
                lista.retain(|(e, g)| !(*e == empresa && g.clave == p.clave));
                lista.push((empresa, nueva));
                cambiadas += 1;
            }
        }
        Ok(cambiadas)
    }

    async fn borrar_propuestas(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<u64, ErrorPersistencia> {
        let mut lista = self.propuestas.lock().unwrap();
        let antes = lista.len();
        lista.retain(|(e, p)| !(*e == empresa && ids.contains(&p.id)));
        Ok(u64::try_from(antes - lista.len()).unwrap())
    }

    async fn descartar_propuesta(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        _: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut lista = self.propuestas.lock().unwrap();
        let Some((_, p)) = lista
            .iter_mut()
            .find(|(e, p)| *e == empresa && p.id == id && !p.descartada)
        else {
            return Ok(false);
        };
        p.descartada = true;
        Ok(true)
    }
}

// ---------------------------------------------------------------------------------------------------
// Entorno
// ---------------------------------------------------------------------------------------------------

struct Entorno {
    casos: CasosDeUso<()>,
    memoria: Arc<Memoria>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

fn entorno() -> Entorno {
    let memoria = Arc::new(Memoria::con_catalogo());
    // Las empresas 1 y 2 trabajan con las cinco transportadoras de Colombia.
    *memoria.de_empresa.lock().unwrap() = [1, 2]
        .into_iter()
        .flat_map(|empresa| {
            (1..=5).map(move |id| (IdEmpresa::nuevo(empresa), IdTransportadora::nuevo(id), None))
        })
        .collect();
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        catalogo: memoria.clone(),
        empresas: memoria.clone(),
        productos: memoria.clone(),
        usos: memoria.clone(),
        direcciones: memoria.clone(),
        auditoria: auditoria.clone(),
        eventos: notificaciones.clone(),
    };
    Entorno {
        casos,
        memoria,
        auditoria,
        notificaciones,
    }
}

impl Entorno {
    /// La empresa 1 trabaja solo con estas.
    async fn elegir(&self, ids: &[i16]) -> TransportadorasConVersion {
        let admin = administrador(1);
        let leida = self.casos.transportadoras_de_la_empresa(&admin).await.unwrap();
        let lista: Vec<(i16, Option<&str>)> = ids.iter().map(|id| (*id, None)).collect();
        let datos = DatosTransportadorasDeEmpresa::nuevos(&lista).unwrap();
        self.casos
            .guardar_transportadoras_de_la_empresa(&admin, datos, &leida.version, ip())
            .await
            .unwrap()
    }

    fn desactivar(&self, transportadora: i16) {
        let mut lista = self.memoria.transportadoras.lock().unwrap();
        let t = lista.iter_mut().find(|t| t.id.valor() == transportadora).unwrap();
        t.activa = false;
    }

    /// La empresa 1 vende estos productos en Colombia, y uno en Guatemala; la 2 vende otro.
    fn con_productos(self) -> Self {
        *self.memoria.productos.lock().unwrap() = [
            (1, SHAMPOO, "CO", "Shampoo anticaída"),
            (1, CREMA, "CO", "Crema facial"),
            (1, RELOJ, "CO", "Reloj deportivo"),
            (1, DE_GUATEMALA, "GT", "Crema facial"),
            (2, DE_LA_OTRA, "CO", "Crema facial"),
        ]
        .into_iter()
        .map(|(empresa, id, pais, nombre)| {
            (
                IdEmpresa::nuevo(empresa),
                ProductoResumen {
                    id,
                    pais: pais.into(),
                    nombre: nombre.into(),
                    activo: true,
                },
            )
        })
        .collect();
        self
    }

    fn desactivar_producto(&self, id: i64) {
        let mut lista = self.memoria.productos.lock().unwrap();
        let (_, p) = lista.iter_mut().find(|(_, p)| p.id == id).unwrap();
        p.activo = false;
    }
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

const TCC: i16 = 1;
const ENVIA: i16 = 2;
const COORDINADORA: i16 = 3;
const INTERRAPIDISIMO: i16 = 4;
const VELOCES: i16 = 5;
const SHAMPOO: i64 = 101;
const CREMA: i64 = 102;
const RELOJ: i64 = 103;
const DE_GUATEMALA: i64 = 104;
const DE_LA_OTRA: i64 = 201;
const GRANADA_META: i32 = 4;

fn administrador(empresa: i64) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(empresa),
        IdUsuario::nuevo(10 + empresa),
        Rol::Administrador,
        true,
        [],
    )
}

fn confirmador(permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(20),
        Rol::Confirmador,
        false,
        permisos,
    )
}

fn sesion(es_superadministrador: bool) -> SesionActiva {
    SesionActiva {
        sesion: 1,
        usuario: IdUsuario::nuevo(1),
        nombre: "Ana".into(),
        es_superadministrador,
    }
}

fn recomendacion(ciudad: &str, transportadora: i16, alterna: Option<i16>) -> DatosRecomendacion {
    DatosRecomendacion::nuevos(ciudad, Some(transportadora), alterna, None, &[]).unwrap()
}

/// Unos productos que van con `transportadora` en una ciudad.
fn con(productos: &[i64], transportadora: i16) -> ProductosEscritos<'_> {
    ProductosEscritos {
        productos,
        transportadora,
        alterna: None,
        nota: None,
    }
}

/// Bello: TCC para todos los productos, menos los que van con otra.
fn bello_con(por_producto: &[ProductosEscritos<'_>]) -> DatosRecomendacion {
    DatosRecomendacion::nuevos("Bello", Some(TCC), None, None, por_producto).unwrap()
}

/// Las transportadoras por producto de una ciudad: los nombres de los productos y el de su transportadora.
fn resumen_por_producto(r: &Recomendacion) -> Vec<(Vec<&str>, &str)> {
    r.por_producto
        .iter()
        .map(|p| {
            (
                p.productos.iter().map(|x| x.nombre.as_str()).collect(),
                p.transportadora.nombre.as_str(),
            )
        })
        .collect()
}

fn oficina(departamento: &str, ciudad: &str, direccion: &str) -> DatosOficina {
    DatosOficina::nuevos(Some(departamento), ciudad, direccion, Some(ENVIA), None, true).unwrap()
}

fn campos(error: &ErrorEnvios) -> Vec<(String, String)> {
    match error {
        ErrorEnvios::Datos(errores) => errores
            .iter()
            .map(|e| (e.campo.clone(), e.mensaje.clone()))
            .collect(),
        otro => panic!("se esperaban errores de datos: {otro:?}"),
    }
}

// ---------------------------------------------------------------------------------------------------
// Recomendaciones (ENV-01, ENV-02)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn crear_una_recomendacion_reconoce_el_municipio_audita_y_avisa() {
    let e = entorno();
    let admin = administrador(1);

    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("  Medellín ", TCC, Some(ENVIA)), ip())
        .await
        .unwrap();

    assert_eq!(creada.ciudad, "Medellín");
    assert_eq!(
        creada.municipio.as_ref().map(|m| m.codigo.as_str()),
        Some("05001")
    );
    assert_eq!(creada.transportadora.as_ref().unwrap().nombre, "TCC");
    assert_eq!(creada.alterna.as_ref().map(|a| a.nombre.as_str()), Some("Envía"));
    assert_eq!(creada.version, 1);
    let entradas = e.auditoria.entradas();
    assert_eq!(e.auditoria.acciones(), ["recomendacion.creada"]);
    assert_eq!(entradas[0].empresa, Some(admin.empresa));
    assert_eq!(entradas[0].usuario, Some(admin.usuario));
    assert_eq!(entradas[0].despues.as_ref().unwrap()["municipio"], "05001");
    assert_eq!(e.notificaciones.temas(), ["envios"]);
    assert_eq!(e.casos.recomendaciones(&admin).await.unwrap(), [creada]);
}

#[tokio::test]
async fn una_ciudad_que_no_es_un_unico_municipio_queda_sin_reconocer() {
    let e = entorno();
    let admin = administrador(1);
    // Hay dos Granada (Antioquia y Meta) y Bayunca es un corregimiento: la recomendación se guarda sin
    // municipio y la superadministración la ve en «ciudades sin reconocer».
    for ciudad in ["Granada", "Bayunca"] {
        let creada = e
            .casos
            .crear_recomendacion(&admin, recomendacion(ciudad, TCC, None), ip())
            .await
            .unwrap();
        assert_eq!(creada.municipio, None, "{ciudad}");
    }
}

#[tokio::test]
async fn sin_editar_envios_se_ve_pero_no_se_cambia_nada() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", TCC, None), ip())
        .await
        .unwrap();
    let oficina_creada = e
        .casos
        .crear_oficina(&admin, oficina("Antioquia", "Bello", "Calle 50 # 40-10"), ip())
        .await
        .unwrap();
    let antes = e.auditoria.acciones().len();
    let lector = confirmador([Permiso::GestionarPedidos]);

    assert_eq!(e.casos.recomendaciones(&lector).await.unwrap().len(), 1);
    assert_eq!(e.casos.oficinas(&lector, false).await.unwrap().len(), 1);
    let intentos = [
        e.casos
            .crear_recomendacion(&lector, recomendacion("Medellín", TCC, None), ip())
            .await
            .map(|_| ()),
        e.casos
            .editar_recomendacion(
                &lector,
                creada.id,
                creada.version,
                recomendacion("Bello", ENVIA, None),
                ip(),
            )
            .await
            .map(|_| ()),
        e.casos.borrar_recomendacion(&lector, creada.id, ip()).await,
        e.casos
            .crear_oficina(
                &lector,
                oficina("Antioquia", "Medellín", "Carrera 70 # 1-1"),
                ip(),
            )
            .await
            .map(|_| ()),
        e.casos
            .editar_oficina(
                &lector,
                oficina_creada.id,
                oficina_creada.version,
                oficina("Antioquia", "Bello", "Otra dirección 1"),
                ip(),
            )
            .await
            .map(|_| ()),
    ];
    for intento in intentos {
        assert!(matches!(intento, Err(ErrorEnvios::SinPermiso)), "{intento:?}");
    }
    assert_eq!(e.auditoria.acciones().len(), antes);
    assert_eq!(e.casos.recomendaciones(&admin).await.unwrap(), [creada]);

    // Con el permiso marcado, el confirmador sí edita.
    let editor = confirmador([Permiso::EditarEnvios]);
    e.casos
        .crear_recomendacion(&editor, recomendacion("Medellín", TCC, None), ip())
        .await
        .unwrap();
}

#[tokio::test]
async fn solo_se_eligen_transportadoras_activas_del_catalogo() {
    let e = entorno();
    let admin = administrador(1);
    e.desactivar(VELOCES);

    let error = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", 99, Some(VELOCES)), ip())
        .await
        .unwrap_err();

    assert_eq!(
        campos(&error),
        [
            ("transportadora_id".into(), "Esa transportadora no existe.".into()),
            (
                "alterna_id".into(),
                "Esa transportadora está desactivada. Elige otra.".into()
            ),
        ]
    );
    let error = e
        .casos
        .crear_oficina(
            &admin,
            DatosOficina::nuevos(None, "Bello", "Calle 1 # 2-3", Some(VELOCES), None, true).unwrap(),
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(campos(&error)[0].0, "transportadora_id");
    assert!(e.memoria.recomendaciones.lock().unwrap().is_empty());
    assert!(e.memoria.oficinas.lock().unwrap().is_empty());
    assert!(e.auditoria.acciones().is_empty());
}

#[tokio::test]
async fn al_editar_se_conserva_la_transportadora_desactivada_que_ya_tenia() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", VELOCES, None), ip())
        .await
        .unwrap();
    e.desactivar(VELOCES);

    // Cambiar solo la nota no obliga a cambiar de transportadora…
    let datos =
        DatosRecomendacion::nuevos("Bello", Some(VELOCES), None, Some("Solo contraentrega"), &[]).unwrap();
    let editada = e
        .casos
        .editar_recomendacion(&admin, creada.id, creada.version, datos, ip())
        .await
        .unwrap();
    assert_eq!(editada.nota.as_deref(), Some("Solo contraentrega"));
    assert_eq!(editada.version, 2);

    // …pero una desactivada que el registro ya no tiene no se vuelve a elegir.
    let cambiada = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            editada.version,
            recomendacion("Bello", TCC, None),
            ip(),
        )
        .await
        .unwrap();
    let error = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            cambiada.version,
            recomendacion("Bello", TCC, Some(VELOCES)),
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(campos(&error)[0].0, "alterna_id");
}

#[tokio::test]
async fn editar_con_una_version_vieja_es_un_conflicto() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", TCC, None), ip())
        .await
        .unwrap();
    e.casos
        .editar_recomendacion(
            &admin,
            creada.id,
            creada.version,
            recomendacion("Bello", ENVIA, None),
            ip(),
        )
        .await
        .unwrap();

    // Otra persona tenía abierta la versión 1.
    let error = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            creada.version,
            recomendacion("Bello", COORDINADORA, None),
            ip(),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, ErrorEnvios::Cambiado));
    let guardada = e.casos.recomendaciones(&admin).await.unwrap();
    assert_eq!(guardada[0].transportadora.as_ref().unwrap().nombre, "Envía");
    assert_eq!(
        e.auditoria.acciones(),
        ["recomendacion.creada", "recomendacion.editada"]
    );
}

#[tokio::test]
async fn una_ciudad_tiene_una_sola_recomendacion() {
    let e = entorno();
    let admin = administrador(1);
    e.casos
        .crear_recomendacion(&admin, recomendacion("Medellín", TCC, None), ip())
        .await
        .unwrap();

    for ciudad in ["MEDELLIN", "medellín"] {
        let error = e
            .casos
            .crear_recomendacion(&admin, recomendacion(ciudad, ENVIA, None), ip())
            .await
            .unwrap_err();
        assert!(
            matches!(error, ErrorEnvios::CiudadRepetida),
            "{ciudad}: {error:?}"
        );
    }
    // Otra empresa sí puede tener la suya.
    e.casos
        .crear_recomendacion(&administrador(2), recomendacion("Medellín", ENVIA, None), ip())
        .await
        .unwrap();
}

#[tokio::test]
async fn lo_de_otra_empresa_no_existe() {
    let e = entorno();
    let creada = e
        .casos
        .crear_recomendacion(&administrador(1), recomendacion("Bello", TCC, None), ip())
        .await
        .unwrap();
    let oficina_creada = e
        .casos
        .crear_oficina(
            &administrador(1),
            oficina("Antioquia", "Bello", "Calle 50 # 40-10"),
            ip(),
        )
        .await
        .unwrap();
    let ajeno = administrador(2);

    assert!(e.casos.recomendaciones(&ajeno).await.unwrap().is_empty());
    assert!(e.casos.oficinas(&ajeno, true).await.unwrap().is_empty());
    let editar = e
        .casos
        .editar_recomendacion(
            &ajeno,
            creada.id,
            creada.version,
            recomendacion("Bello", ENVIA, None),
            ip(),
        )
        .await;
    assert!(matches!(editar, Err(ErrorEnvios::RecomendacionNoEncontrada)));
    let borrar = e.casos.borrar_recomendacion(&ajeno, creada.id, ip()).await;
    assert!(matches!(borrar, Err(ErrorEnvios::RecomendacionNoEncontrada)));
    let editar_oficina = e
        .casos
        .editar_oficina(
            &ajeno,
            oficina_creada.id,
            oficina_creada.version,
            oficina("Antioquia", "Bello", "Calle 50 # 40-10"),
            ip(),
        )
        .await;
    assert!(matches!(editar_oficina, Err(ErrorEnvios::OficinaNoEncontrada)));
    assert_eq!(e.memoria.recomendaciones.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn borrar_una_recomendacion_guarda_lo_que_tenia() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", TCC, None), ip())
        .await
        .unwrap();

    e.casos
        .borrar_recomendacion(&admin, creada.id, ip())
        .await
        .unwrap();

    assert!(e.casos.recomendaciones(&admin).await.unwrap().is_empty());
    let borrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(borrada.accion, "recomendacion.borrada");
    assert_eq!(borrada.antes.unwrap()["ciudad"], "Bello");
    assert_eq!(borrada.despues, None);
    let otra_vez = e.casos.borrar_recomendacion(&admin, creada.id, ip()).await;
    assert!(matches!(otra_vez, Err(ErrorEnvios::RecomendacionNoEncontrada)));
}

#[tokio::test]
async fn en_una_ciudad_unos_productos_van_con_otra_transportadora() {
    let e = entorno().con_productos();
    let admin = administrador(1);
    let datos = DatosRecomendacion::nuevos(
        "Medellín",
        Some(TCC),
        Some(ENVIA),
        None,
        &[
            con(&[SHAMPOO], COORDINADORA),
            ProductosEscritos {
                alterna: Some(TCC),
                nota: Some("Sale de Bogotá"),
                ..con(&[RELOJ], ENVIA)
            },
            con(&[CREMA], COORDINADORA),
        ],
    )
    .unwrap();

    let creada = e.casos.crear_recomendacion(&admin, datos, ip()).await.unwrap();

    assert_eq!(
        creada.transportadora.as_ref().unwrap().nombre,
        "TCC",
        "la de los demás productos"
    );
    assert_eq!(
        resumen_por_producto(&creada),
        [
            (vec!["Crema facial", "Shampoo anticaída"], "Coordinadora"),
            (vec!["Reloj deportivo"], "Envía"),
        ],
        "juntos los que van igual, por nombre"
    );
    let reloj = &creada.por_producto[1];
    assert_eq!(reloj.alterna.as_ref().map(|a| a.nombre.as_str()), Some("TCC"));
    assert_eq!(reloj.nota.as_deref(), Some("Sale de Bogotá"));
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(
        entrada.despues.unwrap()["por_producto"],
        serde_json::json!([
            { "productos": ["Crema facial", "Shampoo anticaída"], "transportadora": "Coordinadora",
              "alterna": null, "nota": null },
            { "productos": ["Reloj deportivo"], "transportadora": "Envía", "alterna": "TCC",
              "nota": "Sale de Bogotá" },
        ])
    );
    assert_eq!(e.notificaciones.temas(), ["envios"]);

    // Los ve cualquiera de la empresa. Al editar, el que no viene vuelve a ir con la de la ciudad.
    let lector = confirmador([Permiso::GestionarPedidos]);
    assert_eq!(
        e.casos.recomendaciones(&lector).await.unwrap(),
        std::slice::from_ref(&creada)
    );
    let datos =
        DatosRecomendacion::nuevos("Medellín", Some(TCC), None, None, &[con(&[CREMA], VELOCES)]).unwrap();
    let editada = e
        .casos
        .editar_recomendacion(&admin, creada.id, creada.version, datos, ip())
        .await
        .unwrap();
    assert_eq!(editada.version, 2);
    assert_eq!(
        resumen_por_producto(&editada),
        [(vec!["Crema facial"], "Veloces")]
    );
}

#[tokio::test]
async fn una_ciudad_puede_tener_solo_la_transportadora_de_algunos_productos() {
    let e = entorno().con_productos();
    let admin = administrador(1);
    let datos =
        DatosRecomendacion::nuevos("Medellín", None, None, None, &[con(&[CREMA], COORDINADORA)]).unwrap();

    let creada = e.casos.crear_recomendacion(&admin, datos, ip()).await.unwrap();

    assert_eq!(creada.transportadora, None, "«Ninguna» para los demás productos");
    assert_eq!(creada.alterna, None);
    assert_eq!(
        resumen_por_producto(&creada),
        [(vec!["Crema facial"], "Coordinadora")]
    );
    let entrada = e.auditoria.entradas().pop().unwrap().despues.unwrap();
    assert_eq!(entrada["transportadora"], serde_json::Value::Null);
    let descarga = e.casos.descargar(&admin, ip()).await.unwrap();
    let libro = crate::dominio::libro::pruebas::leer(descarga.contenido);
    assert_eq!(
        hoja(&libro, "Transportadoras")[1..],
        [
            fila(&["Medellín", "Antioquia", "Los demás", "Ninguna", "", ""]),
            fila(&["Medellín", "Antioquia", "Crema facial", "Coordinadora", "", ""]),
        ]
    );

    // Una ciudad con la suya (y su alterna) también puede quedar solo con la de sus productos, y al revés.
    let bello = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", TCC, Some(ENVIA)), ip())
        .await
        .unwrap();
    let sin_la_suya =
        DatosRecomendacion::nuevos("Bello", None, None, None, &[con(&[RELOJ], VELOCES)]).unwrap();
    let editada = e
        .casos
        .editar_recomendacion(&admin, bello.id, bello.version, sin_la_suya, ip())
        .await
        .unwrap();
    assert_eq!((editada.transportadora, editada.alterna), (None, None));
    let otra_vez = e
        .casos
        .editar_recomendacion(
            &admin,
            bello.id,
            editada.version,
            bello_con(&[con(&[RELOJ], VELOCES)]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(otra_vez.transportadora.map(|t| t.nombre).as_deref(), Some("TCC"));
}

#[tokio::test]
async fn los_productos_de_una_ciudad_son_activos_y_del_catalogo_de_colombia() {
    let e = entorno().con_productos();
    let admin = administrador(1);
    e.desactivar_producto(RELOJ);

    let error = e
        .casos
        .crear_recomendacion(
            &admin,
            bello_con(&[
                con(&[CREMA], ENVIA),
                con(&[RELOJ], COORDINADORA),
                con(&[DE_GUATEMALA], COORDINADORA),
                con(&[DE_LA_OTRA], COORDINADORA),
            ]),
            ip(),
        )
        .await
        .unwrap_err();

    assert_eq!(
        campos(&error),
        [
            (
                "por_producto.1.productos".into(),
                "«Reloj deportivo» está desactivado: elige otro.".into()
            ),
            (
                "por_producto.2.productos".into(),
                "«Crema facial» es de otro país: elige productos de Colombia.".into()
            ),
            (
                "por_producto.3.productos".into(),
                "Uno de los productos ya no está en el catálogo: recarga y vuelve a elegir.".into()
            ),
        ]
    );
    assert!(e.memoria.recomendaciones.lock().unwrap().is_empty());

    // Uno que la ciudad ya tenía se conserva aunque se desactive; en otra ciudad no se elige.
    let creada = e
        .casos
        .crear_recomendacion(&admin, bello_con(&[con(&[CREMA], ENVIA)]), ip())
        .await
        .unwrap();
    e.desactivar_producto(CREMA);
    let editada = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            creada.version,
            bello_con(&[con(&[CREMA, SHAMPOO], ENVIA)]),
            ip(),
        )
        .await
        .unwrap();
    let activos: Vec<bool> = editada.por_producto[0]
        .productos
        .iter()
        .map(|p| p.activo)
        .collect();
    assert_eq!(activos, [false, true]);
    let en_otra = DatosRecomendacion::nuevos("Cali", Some(TCC), None, None, &[con(&[CREMA], ENVIA)]).unwrap();
    let error = e
        .casos
        .crear_recomendacion(&admin, en_otra, ip())
        .await
        .unwrap_err();
    assert_eq!(campos(&error)[0].0, "por_producto.0.productos");
}

#[tokio::test]
async fn la_transportadora_de_un_producto_tambien_es_de_la_lista_de_la_empresa() {
    let e = entorno().con_productos();
    let admin = administrador(1);
    e.elegir(&[TCC, ENVIA]).await;
    e.desactivar(VELOCES);

    let error = e
        .casos
        .crear_recomendacion(
            &admin,
            bello_con(&[
                con(&[CREMA], ENVIA),
                ProductosEscritos {
                    alterna: Some(VELOCES),
                    ..con(&[RELOJ], COORDINADORA)
                },
            ]),
            ip(),
        )
        .await
        .unwrap_err();
    let con_error: Vec<String> = campos(&error).into_iter().map(|(campo, _)| campo).collect();
    assert_eq!(
        con_error,
        ["por_producto.1.transportadora_id", "por_producto.1.alterna_id"]
    );

    // Al editar, las que la ciudad ya tenía se aceptan aunque la empresa las haya quitado de su lista.
    let creada = e
        .casos
        .crear_recomendacion(&admin, bello_con(&[con(&[CREMA], ENVIA)]), ip())
        .await
        .unwrap();
    e.elegir(&[TCC]).await;
    let editada = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            creada.version,
            bello_con(&[con(&[CREMA, RELOJ], ENVIA)]),
            ip(),
        )
        .await
        .unwrap();
    assert!(!editada.por_producto[0].transportadora.de_la_empresa);
}

#[tokio::test]
async fn quien_edita_envios_elige_entre_los_productos_activos_de_colombia() {
    let e = entorno().con_productos();
    e.desactivar_producto(RELOJ);
    let sin_permiso = confirmador([Permiso::GestionarPedidos, Permiso::GestionarProductos]);
    assert!(matches!(
        e.casos.productos_para_elegir(&sin_permiso).await,
        Err(ErrorEnvios::SinPermiso)
    ));

    let editor = confirmador([Permiso::EditarEnvios]);
    let lista = e.casos.productos_para_elegir(&editor).await.unwrap();

    let ids: Vec<i64> = lista.iter().map(|p| p.id).collect();
    assert_eq!(ids, [CREMA, SHAMPOO], "por nombre, sin el de Guatemala");
}

// ---------------------------------------------------------------------------------------------------
// Oficinas (ENV-03, ENV-04)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn una_oficina_se_reconoce_con_su_departamento() {
    let e = entorno();
    let admin = administrador(1);

    let en_meta = e
        .casos
        .crear_oficina(&admin, oficina("Meta", "Granada", "Calle 15 # 14-20"), ip())
        .await
        .unwrap();
    let sin_departamento = e
        .casos
        .crear_oficina(
            &admin,
            DatosOficina::nuevos(None, "Granada", "Calle 15 # 14-20", None, None, true).unwrap(),
            ip(),
        )
        .await
        .unwrap();

    assert_eq!(en_meta.municipio.map(|m| m.codigo), Some("50313".into()));
    assert_eq!(sin_departamento.municipio, None, "hay dos Granada");
    assert_eq!(sin_departamento.departamento, "");
    assert_eq!(e.auditoria.acciones(), ["oficina.creada", "oficina.creada"]);
}

#[tokio::test]
async fn desactivar_una_oficina_la_esconde_de_quien_no_edita() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_oficina(&admin, oficina("Antioquia", "Bello", "Calle 50 # 40-10"), ip())
        .await
        .unwrap();
    let mut datos = oficina("Antioquia", "Bello", "Calle 50 # 40-10");
    datos.activa = false;

    let desactivada = e
        .casos
        .editar_oficina(&admin, creada.id, creada.version, datos, ip())
        .await
        .unwrap();

    assert!(!desactivada.activa);
    assert_eq!(e.auditoria.acciones(), ["oficina.creada", "oficina.desactivada"]);
    let lector = confirmador([Permiso::GestionarPedidos]);
    assert!(e.casos.oficinas(&lector, true).await.unwrap().is_empty());
    assert!(e.casos.oficinas(&admin, false).await.unwrap().is_empty());
    assert_eq!(
        e.casos.oficinas(&admin, true).await.unwrap(),
        std::slice::from_ref(&desactivada)
    );

    // Volver a activarla es una edición más.
    let activa = e
        .casos
        .editar_oficina(
            &admin,
            creada.id,
            desactivada.version,
            oficina("Antioquia", "Bello", "Calle 50 # 40-10"),
            ip(),
        )
        .await
        .unwrap();
    assert!(activa.activa);
    assert_eq!(e.auditoria.acciones().last(), Some(&"oficina.editada"));
}

#[tokio::test]
async fn una_oficina_repetida_o_cambiada_por_otra_persona_es_un_conflicto() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_oficina(&admin, oficina("Antioquia", "Bello", "Calle 50 # 40-10"), ip())
        .await
        .unwrap();

    let repetida = e
        .casos
        .crear_oficina(&admin, oficina("ANTIOQUIA", "bello", "calle 50 # 40-10"), ip())
        .await;
    assert!(
        matches!(repetida, Err(ErrorEnvios::OficinaRepetida)),
        "{repetida:?}"
    );

    let vieja = e
        .casos
        .editar_oficina(
            &admin,
            creada.id,
            creada.version + 1,
            oficina("Antioquia", "Bello", "Otra 1"),
            ip(),
        )
        .await;
    assert!(matches!(vieja, Err(ErrorEnvios::Cambiado)), "{vieja:?}");
}

// ---------------------------------------------------------------------------------------------------
// Catálogo (cualquier persona con sesión)
// ---------------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------------
// Transportadoras de la empresa
// ---------------------------------------------------------------------------------------------------

fn lista(elegidas: &[(i16, Option<&str>)]) -> DatosTransportadorasDeEmpresa {
    DatosTransportadorasDeEmpresa::nuevos(elegidas).unwrap()
}

fn nombres(lista: &TransportadorasConVersion) -> Vec<&str> {
    lista.transportadoras.iter().map(|t| t.nombre.as_str()).collect()
}

#[tokio::test]
async fn la_lista_de_la_empresa_la_ve_cualquiera_y_la_cambia_quien_edita_envios() {
    let e = entorno();
    let admin = administrador(1);
    let lector = confirmador([Permiso::GestionarPedidos]);
    let leida = e.casos.transportadoras_de_la_empresa(&lector).await.unwrap();
    assert_eq!(
        nombres(&leida),
        ["Coordinadora", "Envía", "Interrapidísimo", "TCC", "Veloces"]
    );

    let error = e
        .casos
        .guardar_transportadoras_de_la_empresa(&lector, lista(&[(TCC, None)]), &leida.version, ip())
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorEnvios::SinPermiso));

    let guardada = e
        .casos
        .guardar_transportadoras_de_la_empresa(
            &admin,
            lista(&[(TCC, Some(" No recoge  los sábados ")), (ENVIA, None)]),
            &leida.version,
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(nombres(&guardada), ["Envía", "TCC"]);
    assert_eq!(
        guardada.transportadoras[1].nota.as_deref(),
        Some("No recoge los sábados")
    );
    assert_ne!(guardada.version, leida.version);
    assert_eq!(
        e.casos.transportadoras_de_la_empresa(&lector).await.unwrap(),
        guardada
    );
    assert_eq!(e.auditoria.acciones(), ["transportadoras_de_empresa.cambiadas"]);
    let entrada = &e.auditoria.entradas()[0];
    assert_eq!(entrada.empresa, Some(admin.empresa));
    assert_eq!(
        entrada.despues.as_ref().unwrap()["transportadoras"][1]["nota"],
        "No recoge los sábados"
    );
    assert_eq!(e.notificaciones.temas(), ["envios"]);

    // Otra persona tenía abierta la lista de antes.
    let error = e
        .casos
        .guardar_transportadoras_de_la_empresa(&admin, lista(&[]), &leida.version, ip())
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorEnvios::Cambiado));

    // Guardar lo mismo no deja rastro; la otra empresa no cambió.
    let igual = e
        .casos
        .guardar_transportadoras_de_la_empresa(
            &admin,
            lista(&[(ENVIA, None), (TCC, Some("No recoge los sábados"))]),
            &guardada.version,
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(igual, guardada);
    assert_eq!(e.auditoria.acciones().len(), 1);
    let otra = e
        .casos
        .transportadoras_de_la_empresa(&administrador(2))
        .await
        .unwrap();
    assert_eq!(otra.transportadoras.len(), 5);
}

#[tokio::test]
async fn a_la_lista_solo_se_agregan_transportadoras_activas_del_catalogo() {
    let e = entorno();
    let admin = administrador(1);
    e.elegir(&[TCC, VELOCES]).await;
    e.desactivar(VELOCES);
    e.desactivar(ENVIA);
    let leida = e.casos.transportadoras_de_la_empresa(&admin).await.unwrap();
    assert!(
        !leida
            .transportadoras
            .iter()
            .find(|t| t.id == VELOCES)
            .unwrap()
            .activa
    );

    let error = e
        .casos
        .guardar_transportadoras_de_la_empresa(
            &admin,
            lista(&[(TCC, None), (VELOCES, None), (ENVIA, None), (99, None)]),
            &leida.version,
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        campos(&error),
        [
            (
                "transportadoras".into(),
                "Envía está desactivada: no se puede agregar.".into()
            ),
            (
                "transportadoras".into(),
                "Una de las transportadoras ya no existe. Recarga la página.".into()
            ),
        ]
    );

    // La desactivada que ya estaba se queda (con su nota nueva).
    let guardada = e
        .casos
        .guardar_transportadoras_de_la_empresa(
            &admin,
            lista(&[(TCC, None), (VELOCES, Some("Ya no la usamos"))]),
            &leida.version,
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(nombres(&guardada), ["TCC", "Veloces"]);
}

#[tokio::test]
async fn los_formularios_solo_eligen_transportadoras_de_la_lista() {
    let e = entorno();
    let admin = administrador(1);
    let creada = e
        .casos
        .crear_recomendacion(&admin, recomendacion("Bello", VELOCES, Some(TCC)), ip())
        .await
        .unwrap();
    let oficina_creada = e
        .casos
        .crear_oficina(
            &admin,
            DatosOficina::nuevos(None, "Bello", "Calle 1 # 2-3", Some(VELOCES), None, true).unwrap(),
            ip(),
        )
        .await
        .unwrap();
    assert!(creada.transportadora.as_ref().unwrap().de_la_empresa);
    e.elegir(&[TCC, ENVIA]).await;

    // Lo que ya tenía Veloces la conserva, marcada como fuera de la lista…
    let leida = e.casos.recomendaciones(&admin).await.unwrap().remove(0);
    assert!(!leida.transportadora.as_ref().unwrap().de_la_empresa);
    assert!(leida.alterna.as_ref().unwrap().de_la_empresa);
    let oficina_leida = e.casos.oficinas(&admin, false).await.unwrap().remove(0);
    assert!(!oficina_leida.transportadora.as_ref().unwrap().de_la_empresa);
    let datos =
        DatosRecomendacion::nuevos("Bello", Some(VELOCES), Some(TCC), Some("Solo contraentrega"), &[])
            .unwrap();
    let editada = e
        .casos
        .editar_recomendacion(&admin, creada.id, creada.version, datos, ip())
        .await
        .unwrap();
    assert_eq!(editada.nota.as_deref(), Some("Solo contraentrega"));

    // …pero no se elige de nuevo, ni otra que no esté en la lista.
    let fuera = "Esa transportadora no está en la lista de la empresa. Agrégala primero en «Transportadoras de la empresa».";
    let error = e
        .casos
        .crear_recomendacion(
            &admin,
            recomendacion("Medellín", INTERRAPIDISIMO, Some(VELOCES)),
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        campos(&error),
        [
            ("transportadora_id".into(), fuera.into()),
            ("alterna_id".into(), fuera.into()),
        ]
    );
    let error = e
        .casos
        .editar_recomendacion(
            &admin,
            creada.id,
            editada.version,
            recomendacion("Bello", TCC, Some(COORDINADORA)),
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(campos(&error), [("alterna_id".into(), fuera.into())]);
    let error = e
        .casos
        .crear_oficina(&admin, oficina("Antioquia", "Medellín", "Carrera 70 # 1-1"), ip())
        .await;
    assert!(error.is_ok(), "Envía está en la lista: {error:?}");
    let error = e
        .casos
        .editar_oficina(
            &admin,
            oficina_creada.id,
            oficina_creada.version,
            DatosOficina::nuevos(None, "Bello", "Calle 1 # 2-3", Some(COORDINADORA), None, true).unwrap(),
            ip(),
        )
        .await
        .unwrap_err();
    assert_eq!(campos(&error), [("transportadora_id".into(), fuera.into())]);
}

#[tokio::test]
async fn el_catalogo_de_transportadoras_es_por_pais() {
    let e = entorno();
    e.desactivar(VELOCES);

    let activas = e.casos.transportadoras_del_pais(None, false).await.unwrap();
    let nombres: Vec<&str> = activas.iter().map(|t| t.nombre.as_str()).collect();
    assert_eq!(nombres, ["Coordinadora", "Envía", "Interrapidísimo", "TCC"]);
    assert_eq!(
        e.casos
            .transportadoras_del_pais(Some("CO"), true)
            .await
            .unwrap()
            .len(),
        5
    );
    assert!(
        e.casos
            .transportadoras_del_pais(Some("GT"), true)
            .await
            .unwrap()
            .is_empty()
    );
    let error = e
        .casos
        .transportadoras_del_pais(Some("col"), false)
        .await
        .unwrap_err();
    assert_eq!(campos(&error)[0].0, "pais");
}

#[tokio::test]
async fn los_municipios_se_buscan_desde_dos_letras() {
    let e = entorno();

    assert!(e.casos.buscar_municipios(" g ").await.unwrap().is_empty());
    let granadas = e.casos.buscar_municipios("  GRAN ").await.unwrap();
    let departamentos: Vec<&str> = granadas.iter().map(|m| m.departamento.as_str()).collect();
    assert_eq!(departamentos, ["Antioquia", "Meta"]);
}

// ---------------------------------------------------------------------------------------------------
// Superadministración (ENV-05, ENV-06)
// ---------------------------------------------------------------------------------------------------

fn transportadora(nombre: &str, alias: &[&str]) -> DatosTransportadora {
    let alias: Vec<String> = alias.iter().map(|a| (*a).to_owned()).collect();
    DatosTransportadora::nuevos(nombre, Some("https://rastreo.ejemplo.co/{guia}"), true, &alias).unwrap()
}

#[tokio::test]
async fn solo_la_superadministracion_cambia_los_catalogos() {
    let e = entorno();
    let persona = sesion(false);
    let escrita = || CiudadEscrita::nueva(Some("Meta"), "Granada (M)").unwrap();

    let intentos = [
        e.casos
            .transportadoras_de_la_plataforma(&persona)
            .await
            .map(|_| ()),
        e.casos
            .crear_transportadora(&persona, "CO", transportadora("Wiilog", &[]), ip())
            .await
            .map(|_| ()),
        e.casos
            .editar_transportadora(&persona, TCC, transportadora("TCC", &[]), ip())
            .await
            .map(|_| ()),
        e.casos.alias_de_municipios(&persona, None).await.map(|_| ()),
        e.casos
            .guardar_alias_municipio(&persona, "CO", escrita(), GRANADA_META, ip())
            .await
            .map(|_| ()),
        e.casos
            .borrar_alias_municipio(&persona, "CO", escrita(), ip())
            .await,
        e.casos.ciudades_sin_reconocer(&persona).await.map(|_| ()),
    ];

    for intento in intentos {
        assert!(matches!(intento, Err(ErrorEnvios::SinPermiso)), "{intento:?}");
    }
    assert_eq!(e.memoria.transportadoras.lock().unwrap().len(), 5);
    assert!(e.memoria.alias_municipios.lock().unwrap().is_empty());
    assert!(e.auditoria.acciones().is_empty());
}

#[tokio::test]
async fn crear_una_transportadora_en_un_pais_con_sus_alias() {
    let e = entorno();
    let superadmin = sesion(true);

    let creada = e
        .casos
        .crear_transportadora(
            &superadmin,
            "GT",
            transportadora("Cargo Expreso", &["CARGO-EXPRESO"]),
            ip(),
        )
        .await
        .unwrap();

    assert_eq!(creada.pais.codigo(), "GT");
    assert_eq!(creada.alias, ["cargo-expreso"]);
    assert_eq!(
        creada.url_rastreo.as_deref(),
        Some("https://rastreo.ejemplo.co/{guia}")
    );
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "transportadora.creada");
    assert_eq!(entrada.empresa, None);
    assert_eq!(entrada.despues.unwrap()["alias"][0], "cargo-expreso");
    assert_eq!(e.notificaciones.temas(), ["envios"]);
    // El mismo nombre en otro país es otra transportadora; en el mismo, un conflicto.
    e.casos
        .crear_transportadora(&superadmin, "CO", transportadora("Cargo Expreso", &[]), ip())
        .await
        .unwrap();
    let repetida = e
        .casos
        .crear_transportadora(&superadmin, "GT", transportadora("CARGO EXPRESO", &[]), ip())
        .await;
    assert!(
        matches!(repetida, Err(ErrorEnvios::TransportadoraRepetida)),
        "{repetida:?}"
    );
}

#[tokio::test]
async fn un_alias_de_otra_transportadora_se_rechaza() {
    let e = entorno();
    let superadmin = sesion(true);

    let error = e
        .casos
        .editar_transportadora(
            &superadmin,
            TCC,
            transportadora("TCC", &["TCC S.A.", "Inter Rapidísimo", "envia"]),
            ip(),
        )
        .await
        .unwrap_err();

    // Uno es alias de Interrapidísimo; el otro, el nombre de Envía. Con Postgres nada queda guardado.
    let ErrorEnvios::AliasRepetidos(repetidos) = error else {
        panic!("se esperaba AliasRepetidos: {error:?}");
    };
    assert_eq!(repetidos, ["Inter Rapidísimo", "envia"]);
    assert!(e.auditoria.acciones().is_empty());
}

#[tokio::test]
async fn editar_una_transportadora_audita_antes_y_despues() {
    let e = entorno();
    let superadmin = sesion(true);
    let datos = DatosTransportadora::nuevos("TCC", None, false, &["tcc s.a.".into()]).unwrap();

    let editada = e
        .casos
        .editar_transportadora(&superadmin, TCC, datos, ip())
        .await
        .unwrap();

    assert!(!editada.activa);
    assert_eq!(editada.alias, ["tcc s.a."]);
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "transportadora.editada");
    assert_eq!(entrada.antes.unwrap()["activa"], true);
    assert_eq!(entrada.despues.unwrap()["activa"], false);
    let no_existe = e
        .casos
        .editar_transportadora(&superadmin, 99, transportadora("Otra", &[]), ip())
        .await;
    assert!(matches!(no_existe, Err(ErrorEnvios::TransportadoraNoEncontrada)));
}

#[tokio::test]
async fn el_pais_es_un_codigo_de_dos_letras() {
    let e = entorno();
    let superadmin = sesion(true);

    let error = e
        .casos
        .crear_transportadora(&superadmin, "Colombia", transportadora("Wiilog", &[]), ip())
        .await
        .unwrap_err();

    assert_eq!(campos(&error)[0].0, "pais");
    assert_eq!(e.memoria.transportadoras.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn un_alias_de_ciudad_reconoce_lo_que_estaba_pendiente_en_todas_las_empresas() {
    let e = entorno();
    let superadmin = sesion(true);
    for empresa in [1, 2] {
        e.casos
            .crear_recomendacion(
                &administrador(empresa),
                recomendacion("Granada (M)", TCC, None),
                ip(),
            )
            .await
            .unwrap();
    }
    e.casos
        .crear_oficina(
            &administrador(1),
            oficina("META", "GRANADA (M)", "Calle 15 # 14-20"),
            ip(),
        )
        .await
        .unwrap();

    let (alias, reconocidas) = e
        .casos
        .guardar_alias_municipio(
            &superadmin,
            "CO",
            CiudadEscrita::nueva(None, " Granada (M) ").unwrap(),
            GRANADA_META,
            ip(),
        )
        .await
        .unwrap();

    assert_eq!(
        (alias.departamento.as_str(), alias.ciudad.as_str()),
        ("", "granada (m)")
    );
    assert_eq!(alias.municipio.departamento, "Meta");
    assert_eq!(reconocidas, 3);
    for empresa in [1, 2] {
        let lista = e.casos.recomendaciones(&administrador(empresa)).await.unwrap();
        assert_eq!(lista[0].municipio.as_ref().map(|m| m.id), Some(GRANADA_META));
    }
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "municipio.alias_guardado");
    assert_eq!(
        (entrada.entidad, entrada.entidad_id),
        ("municipio", GRANADA_META.to_string())
    );
    assert_eq!(entrada.despues.unwrap()["ciudad"], "granada (m)");
    assert_eq!(
        e.casos.alias_de_municipios(&superadmin, None).await.unwrap(),
        [alias]
    );
}

#[tokio::test]
async fn un_alias_de_ciudad_necesita_un_municipio_del_pais() {
    let e = entorno();
    let superadmin = sesion(true);
    let escrita = || CiudadEscrita::nueva(None, "Granada (M)").unwrap();

    for (pais, municipio) in [("CO", 999), ("GT", GRANADA_META)] {
        let error = e
            .casos
            .guardar_alias_municipio(&superadmin, pais, escrita(), municipio, ip())
            .await
            .unwrap_err();
        assert_eq!(campos(&error)[0].0, "municipio_id", "{pais} {municipio}");
    }
    assert!(e.memoria.alias_municipios.lock().unwrap().is_empty());
}

#[tokio::test]
async fn borrar_un_alias_de_ciudad() {
    let e = entorno();
    let superadmin = sesion(true);
    let escrita = || CiudadEscrita::nueva(Some("Meta"), "Granada (M)").unwrap();
    e.casos
        .guardar_alias_municipio(&superadmin, "CO", escrita(), GRANADA_META, ip())
        .await
        .unwrap();

    e.casos
        .borrar_alias_municipio(&superadmin, "CO", escrita(), ip())
        .await
        .unwrap();

    assert!(e.memoria.alias_municipios.lock().unwrap().is_empty());
    assert_eq!(
        e.auditoria.acciones(),
        ["municipio.alias_guardado", "municipio.alias_borrado"]
    );
    let borrado = e.auditoria.entradas().pop().unwrap();
    assert_eq!(borrado.antes.unwrap()["departamento"], "meta");
    let otra_vez = e
        .casos
        .borrar_alias_municipio(&superadmin, "CO", escrita(), ip())
        .await;
    assert!(matches!(otra_vez, Err(ErrorEnvios::AliasNoEncontrado)));
}

#[test]
fn la_ciudad_escrita_de_un_alias_se_valida() {
    let error = CiudadEscrita::nueva(Some(&"x".repeat(61)), " ").unwrap_err();
    let mut campos: Vec<String> = match error {
        ErrorEnvios::Datos(errores) => errores.into_iter().map(|e| e.campo).collect(),
        otro => panic!("{otro:?}"),
    };
    campos.sort();
    assert_eq!(campos, ["ciudad", "departamento"]);
    let sin_departamento = CiudadEscrita::nueva(Some("  "), "Granada").unwrap();
    assert_eq!(sin_departamento.departamento, "");
}

// ---------------------------------------------------------------------------------------------------
// Usos de las oficinas y propuestas (ENV-09)
// ---------------------------------------------------------------------------------------------------

/// Pedidos con esa dirección en Medellín (municipio 1), llevados por Interrapidísimo.
fn en_medellin(direccion: &str, pedidos: u32) -> DireccionDePedidos {
    DireccionDePedidos {
        direccion: direccion.into(),
        departamento: "ANTIOQUIA".into(),
        ciudad: "MEDELLIN".into(),
        municipio: Some(1),
        transportadora: Some(INTERRAPIDISIMO),
        pedidos,
        ultimo: "2026-12-10T15:00:00Z".parse().unwrap(),
    }
}

impl Entorno {
    /// Pedidos de la empresa con esa dirección en Medellín, llevados por Interrapidísimo.
    fn pedidos_con(&self, empresa: i64, direccion: &str, pedidos: u32) {
        self.pedidos_de(empresa, en_medellin(direccion, pedidos));
    }

    fn pedidos_de(&self, empresa: i64, direccion: DireccionDePedidos) {
        self.memoria
            .direcciones
            .lock()
            .unwrap()
            .push((IdEmpresa::nuevo(empresa), direccion));
    }

    /// Los IDs de las propuestas a la vista con esas direcciones, en ese orden.
    async fn propuestas_con(&self, direcciones: &[&str]) -> Vec<i64> {
        let lista = self
            .casos
            .propuestas_de_oficinas(&administrador(1))
            .await
            .unwrap();
        direcciones
            .iter()
            .map(|d| lista.iter().find(|p| p.direccion == *d).unwrap().id)
            .collect()
    }

    async fn revisar(&self) -> RevisionDeOficinas {
        self.casos.revisar_oficinas(&administrador(1)).await.unwrap()
    }

    async fn usos(&self) -> Vec<(String, u32)> {
        let lista = self.casos.oficinas(&administrador(1), true).await.unwrap();
        lista.into_iter().map(|o| (o.direccion, o.usos)).collect()
    }
}

const DE_LA_LISTA: &str = "RECLAMA EN OFICINA - Calle 30 # 65-20";
const NUEVA: &str = "RECLAMA EN OFICINA - AGE/MEDELLIN/ANT/COL/KR 43A 1 50";

#[tokio::test]
async fn revisar_cuenta_los_usos_y_propone_las_direcciones_repetidas() {
    let e = entorno();
    let admin = administrador(1);
    e.casos
        .crear_oficina(&admin, oficina("Antioquia", "Medellín", DE_LA_LISTA), ip())
        .await
        .unwrap();
    e.pedidos_con(1, "reclama en oficina - calle 30 # 65-20", 4);
    e.pedidos_con(1, NUEVA, 3);
    e.pedidos_con(1, "RECLAMA EN OFICINA - AGE/MEDELLIN/ANT/COL/CL 1 1 1", 1);
    e.pedidos_con(1, "Calle 10 # 5-20", 9);
    e.pedidos_con(2, NUEVA, 5);
    let avisos_antes = e.notificaciones.temas().len();

    let revision = e.revisar().await;

    assert_eq!(
        revision,
        RevisionDeOficinas {
            pedidos: 8,
            en_la_lista: 4,
            propuestas: 1,
            hubo_cambios: true,
        }
    );
    assert_eq!(e.usos().await, [(DE_LA_LISTA.to_owned(), 4)]);
    let propuestas = e.casos.propuestas_de_oficinas(&admin).await.unwrap();
    let [propuesta] = propuestas.as_slice() else {
        panic!("una propuesta: {propuestas:?}");
    };
    assert_eq!(propuesta.direccion, NUEVA);
    assert_eq!(propuesta.pedidos, 3);
    assert_eq!(propuesta.ciudad, "MEDELLIN");
    assert_eq!(
        propuesta.municipio.as_ref().map(|m| m.nombre.as_str()),
        Some("Medellín")
    );
    assert_eq!(
        propuesta.transportadora.as_ref().map(|t| t.nombre.as_str()),
        Some("Interrapidísimo")
    );
    assert_eq!(
        e.notificaciones.temas().len(),
        avisos_antes + 1,
        "las pantallas abiertas recargan"
    );

    // Sin cambios en los pedidos, no cambia nada ni se avisa.
    let otra_vez = e.revisar().await;
    assert!(!otra_vez.hubo_cambios);
    assert_eq!(otra_vez.propuestas, 1);
    assert_eq!(e.notificaciones.temas().len(), avisos_antes + 1);
    // La otra empresa tiene lo suyo.
    let de_la_otra = e.casos.revisar_oficinas(&administrador(2)).await.unwrap();
    assert_eq!((de_la_otra.pedidos, de_la_otra.propuestas), (5, 1));
    assert_eq!(e.casos.propuestas_de_oficinas(&admin).await.unwrap().len(), 1);
}

#[tokio::test]
async fn las_propuestas_son_de_quien_edita_envios() {
    let e = entorno();
    let sin_permiso = confirmador([Permiso::GestionarPedidos]);
    assert!(matches!(
        e.casos.propuestas_de_oficinas(&sin_permiso).await,
        Err(ErrorEnvios::SinPermiso)
    ));
    assert!(matches!(
        e.casos.revisar_oficinas(&sin_permiso).await,
        Err(ErrorEnvios::SinPermiso)
    ));
    assert!(matches!(
        e.casos.descartar_propuesta(&sin_permiso, 1, ip()).await,
        Err(ErrorEnvios::SinPermiso)
    ));
    assert!(matches!(
        e.casos.agregar_propuestas(&sin_permiso, &[1], ip()).await,
        Err(ErrorEnvios::SinPermiso)
    ));
    let editor = confirmador([Permiso::EditarEnvios]);
    e.pedidos_con(1, NUEVA, 2);
    assert_eq!(e.casos.revisar_oficinas(&editor).await.unwrap().propuestas, 1);
    assert_eq!(e.casos.propuestas_de_oficinas(&editor).await.unwrap().len(), 1);
}

#[tokio::test]
async fn una_propuesta_descartada_no_vuelve_y_queda_en_la_auditoria() {
    let e = entorno();
    let admin = administrador(1);
    e.pedidos_con(1, NUEVA, 2);
    e.revisar().await;
    let id = e.casos.propuestas_de_oficinas(&admin).await.unwrap()[0].id;

    assert!(matches!(
        e.casos.descartar_propuesta(&administrador(2), id, ip()).await,
        Err(ErrorEnvios::PropuestaNoEncontrada)
    ));
    e.casos.descartar_propuesta(&admin, id, ip()).await.unwrap();

    assert!(e.casos.propuestas_de_oficinas(&admin).await.unwrap().is_empty());
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "oficina_propuesta.descartada");
    assert_eq!(entrada.entidad_id, id.to_string());
    let antes = entrada.antes.as_ref().unwrap();
    assert_eq!(antes["pedidos"], 2);
    assert!(antes.get("direccion").is_none(), "sin la dirección: {antes}");
    assert!(matches!(
        e.casos.descartar_propuesta(&admin, id, ip()).await,
        Err(ErrorEnvios::PropuestaNoEncontrada)
    ));
    // Con más pedidos sigue descartada.
    e.pedidos_con(1, NUEVA, 4);
    assert_eq!(e.revisar().await.propuestas, 0);
    assert!(e.casos.propuestas_de_oficinas(&admin).await.unwrap().is_empty());
}

#[tokio::test]
async fn la_oficina_agregada_con_la_direccion_de_una_propuesta_se_queda_con_sus_pedidos() {
    let e = entorno();
    let admin = administrador(1);
    e.pedidos_con(1, NUEVA, 3);
    e.revisar().await;

    let creada = e
        .casos
        .crear_oficina(&admin, oficina("Antioquia", "Medellín", NUEVA), ip())
        .await
        .unwrap();

    assert_eq!(creada.usos, 3);
    assert!(e.casos.propuestas_de_oficinas(&admin).await.unwrap().is_empty());
    let revision = e.revisar().await;
    assert_eq!((revision.en_la_lista, revision.propuestas), (3, 0));
    assert_eq!(e.usos().await, [(NUEVA.to_owned(), 3)]);
    // Editar la oficina no le cambia los usos.
    let editada = e
        .casos
        .editar_oficina(
            &admin,
            creada.id,
            creada.version,
            oficina("Antioquia", "Medellín", NUEVA),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editada.usos, 3);
}

#[tokio::test]
async fn agregar_todas_las_propuestas_crea_sus_oficinas_con_sus_pedidos() {
    let e = entorno();
    let admin = administrador(1);
    const DE_BELLO: &str = "RECLAMA EN OFICINA - AGE/BELLO/ANT/COL/CL 50 40 10";
    const CON_BARRIO: &str = "RECLAMA EN OFICINA - AGE/MEDELLIN/ANT/COL/KR 43A 1 50 El Poblado";
    const DESCARTADA: &str = "RECLAMA EN OFICINA - Calle 99 # 9-99, la casa de Ana";
    const SIN_VER: &str = "RECLAMA EN OFICINA - Carrera 70 # 1-1";
    // La misma dirección con el barrio llega en más pedidos que sola: igual queda en la oficina de la corta.
    e.pedidos_con(1, NUEVA, 2);
    e.pedidos_con(1, CON_BARRIO, 5);
    // La lleva una que la empresa quitó de su lista: la oficina queda sin transportadora.
    e.pedidos_de(
        1,
        DireccionDePedidos {
            ciudad: "BELLO".into(),
            municipio: Some(2),
            transportadora: Some(VELOCES),
            ..en_medellin(DE_BELLO, 4)
        },
    );
    e.pedidos_con(1, DESCARTADA, 3);
    e.pedidos_con(1, SIN_VER, 2);
    e.pedidos_con(2, NUEVA, 2);
    e.elegir(&[TCC, INTERRAPIDISIMO]).await;
    e.revisar().await;
    e.casos.revisar_oficinas(&administrador(2)).await.unwrap();
    let todas = e.propuestas_con(&[NUEVA, CON_BARRIO, DE_BELLO, DESCARTADA]).await;
    e.casos.descartar_propuesta(&admin, todas[3], ip()).await.unwrap();
    let (avisos, auditadas) = (e.notificaciones.temas().len(), e.auditoria.acciones().len());

    let resultado = e.casos.agregar_propuestas(&admin, &todas, ip()).await.unwrap();

    assert_eq!(
        resultado,
        PropuestasAgregadas {
            agregadas: 2,
            unidas: 1,
            ya_no_estaban: 1,
            omitidas: Vec::new(),
        }
    );
    let mut oficinas = e.casos.oficinas(&admin, true).await.unwrap();
    oficinas.sort_by_key(|o| o.direccion.clone());
    let resumen: Vec<(&str, &str, &str, Option<&str>, u32)> = oficinas
        .iter()
        .map(|o| {
            (
                o.departamento.as_str(),
                o.ciudad.as_str(),
                o.direccion.as_str(),
                o.transportadora.as_ref().map(|t| t.nombre.as_str()),
                o.usos,
            )
        })
        .collect();
    assert_eq!(
        resumen,
        [
            ("Antioquia", "Bello", DE_BELLO, None, 4),
            ("Antioquia", "Medellín", NUEVA, Some("Interrapidísimo"), 7),
        ],
        "con el municipio reconocido, no como lo escribe Dropi"
    );
    assert!(oficinas.iter().all(|o| o.activa && o.municipio.is_some()));
    // Cada oficina queda en la auditoría y las pantallas recargan una sola vez.
    assert_eq!(
        &e.auditoria.acciones()[auditadas..],
        ["oficina.creada", "oficina.creada"]
    );
    assert_eq!(e.notificaciones.temas().len(), avisos + 1);
    // La que no estaba entre las pedidas sigue propuesta, y las de otra empresa no cambian.
    let quedan = e.casos.propuestas_de_oficinas(&admin).await.unwrap();
    assert_eq!(quedan.len(), 1);
    assert_eq!(quedan[0].direccion, SIN_VER);
    assert_eq!(
        e.casos
            .propuestas_de_oficinas(&administrador(2))
            .await
            .unwrap()
            .len(),
        1
    );
    // Al revisar otra vez, los pedidos siguen en sus oficinas.
    let revision = e.revisar().await;
    assert_eq!((revision.en_la_lista, revision.propuestas), (11, 1));
}

#[tokio::test]
async fn una_propuesta_que_no_cabe_en_una_oficina_se_omite_con_el_motivo() {
    let e = entorno();
    let admin = administrador(1);
    let larga = format!("RECLAMA EN OFICINA - Calle 5 # 4-10 {}", "x".repeat(250));
    // Una ciudad que no es un municipio: queda como la escribe Dropi.
    e.pedidos_de(
        1,
        DireccionDePedidos {
            departamento: "BOLIVAR".into(),
            ciudad: "BAYUNCA".into(),
            municipio: None,
            transportadora: None,
            ..en_medellin(NUEVA, 2)
        },
    );
    e.pedidos_con(1, &larga, 3);
    e.revisar().await;
    let ids = e.propuestas_con(&[NUEVA, &larga]).await;

    let resultado = e.casos.agregar_propuestas(&admin, &ids, ip()).await.unwrap();

    assert_eq!(resultado.agregadas, 1);
    assert_eq!(
        resultado.omitidas,
        [PropuestaOmitida {
            ciudad: "MEDELLIN".into(),
            direccion: larga,
            motivo: "Escribe la dirección de la oficina (de 5 a 250 caracteres).".into(),
        }]
    );
    let oficinas = e.casos.oficinas(&admin, true).await.unwrap();
    assert_eq!(
        (oficinas[0].departamento.as_str(), oficinas[0].ciudad.as_str()),
        ("BOLIVAR", "BAYUNCA")
    );
    assert_eq!(oficinas[0].municipio, None);
    assert_eq!(e.casos.propuestas_de_oficinas(&admin).await.unwrap().len(), 1);
}

#[tokio::test]
async fn agregar_propuestas_pide_de_una_a_quinientas() {
    let e = entorno();
    let admin = administrador(1);
    let muchas: Vec<i64> = (1..=501).collect();
    for ids in [&[][..], &muchas] {
        let error = e.casos.agregar_propuestas(&admin, ids, ip()).await.unwrap_err();
        assert_eq!(
            campos(&error),
            [(
                "propuestas".into(),
                "Agrega de 1 a 500 propuestas a la vez.".into()
            )]
        );
    }
    // Las que ya no están no son un error: no hay nada que guardar ni que avisar.
    let resultado = e
        .casos
        .agregar_propuestas(&admin, &[7, 7, 8], ip())
        .await
        .unwrap();
    assert_eq!((resultado.agregadas, resultado.ya_no_estaban), (0, 2));
    assert!(e.notificaciones.temas().is_empty());
}

// ---------------------------------------------------------------------------------------------------
// Descarga en Excel (ENV-11)
// ---------------------------------------------------------------------------------------------------

/// Las filas de una hoja del Excel descargado, como texto (el encabezado primero).
fn hoja(libro: &[(String, Vec<Vec<String>>)], nombre: &str) -> Vec<Vec<String>> {
    libro.iter().find(|(n, _)| n == nombre).unwrap().1.clone()
}

fn fila(celdas: &[&str]) -> Vec<String> {
    celdas.iter().map(|c| (*c).to_owned()).collect()
}

#[tokio::test]
async fn las_transportadoras_y_las_oficinas_se_descargan_en_un_excel_de_dos_hojas() {
    let e = entorno().con_productos();
    let admin = administrador(1);
    let medellin = DatosRecomendacion::nuevos(
        "Medellín",
        Some(TCC),
        Some(ENVIA),
        Some("Bodega en Itagüí"),
        &[
            con(&[SHAMPOO, CREMA], COORDINADORA),
            ProductosEscritos {
                alterna: Some(TCC),
                nota: Some("Sale de Bogotá"),
                ..con(&[RELOJ], ENVIA)
            },
        ],
    )
    .unwrap();
    e.casos.crear_recomendacion(&admin, medellin, ip()).await.unwrap();
    e.casos
        .crear_recomendacion(&admin, recomendacion("Yarumal", INTERRAPIDISIMO, None), ip())
        .await
        .unwrap();
    e.desactivar_producto(RELOJ);
    e.casos
        .crear_oficina(&admin, oficina("Antioquia", "Bello", "Calle 50 # 40-10"), ip())
        .await
        .unwrap();
    let mut apagada = oficina("Antioquia", "Bello", "Carrera 1 # 2-3");
    apagada.activa = false;
    e.casos.crear_oficina(&admin, apagada, ip()).await.unwrap();

    let descarga = e.casos.descargar(&admin, ip()).await.unwrap();

    assert_eq!(descarga.nombre, "transportadoras-y-oficinas.xlsx");
    let libro = crate::dominio::libro::pruebas::leer(descarga.contenido);
    let nombres: Vec<&str> = libro.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(nombres, ["Transportadoras", "Oficinas"]);
    assert_eq!(
        hoja(&libro, "Transportadoras"),
        [
            fila(&[
                "Ciudad",
                "Departamento",
                "Producto",
                "Transportadora",
                "Alterna",
                "Nota"
            ]),
            fila(&[
                "Medellín",
                "Antioquia",
                "Los demás",
                "TCC",
                "Envía",
                "Bodega en Itagüí"
            ]),
            fila(&["Medellín", "Antioquia", "Crema facial", "Coordinadora", "", ""]),
            fila(&[
                "Medellín",
                "Antioquia",
                "Reloj deportivo (desactivado)",
                "Envía",
                "TCC",
                "Sale de Bogotá"
            ]),
            fila(&[
                "Medellín",
                "Antioquia",
                "Shampoo anticaída",
                "Coordinadora",
                "",
                ""
            ]),
            fila(&["Yarumal", "", "Todos", "Interrapidísimo", "", ""]),
        ]
    );
    let oficinas = hoja(&libro, "Oficinas");
    assert_eq!(
        oficinas[0],
        fila(&[
            "Departamento",
            "Ciudad",
            "Dirección",
            "Transportadora",
            "Nota",
            "Usos",
            "Activa"
        ])
    );
    assert!(oficinas.contains(&fila(&[
        "Antioquia",
        "Bello",
        "Calle 50 # 40-10",
        "Envía",
        "",
        "#0",
        "Sí"
    ])));
    assert!(oficinas.contains(&fila(&[
        "Antioquia",
        "Bello",
        "Carrera 1 # 2-3",
        "Envía",
        "",
        "#0",
        "No"
    ])));
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "envios.descargados");
    assert_eq!(
        entrada.despues.unwrap(),
        serde_json::json!({ "ciudades": 2, "oficinas": 2, "con_apagadas": true })
    );

    // Quien descarga listas sin editar envíos: sin las apagadas ni la columna «Activa». Sin `exportar`, nada.
    let lector = confirmador([Permiso::GestionarPedidos, Permiso::Exportar]);
    let libro =
        crate::dominio::libro::pruebas::leer(e.casos.descargar(&lector, ip()).await.unwrap().contenido);
    assert_eq!(
        hoja(&libro, "Oficinas"),
        [
            fila(&[
                "Departamento",
                "Ciudad",
                "Dirección",
                "Transportadora",
                "Nota",
                "Usos"
            ]),
            fila(&["Antioquia", "Bello", "Calle 50 # 40-10", "Envía", "", "#0"]),
        ]
    );
    let sin_permiso = confirmador([Permiso::GestionarPedidos, Permiso::EditarEnvios]);
    let antes = e.auditoria.entradas().len();
    assert!(matches!(
        e.casos.descargar(&sin_permiso, ip()).await,
        Err(ErrorEnvios::SinPermisoParaDescargar)
    ));
    assert_eq!(e.auditoria.entradas().len(), antes, "no queda nada");
    // Otra empresa descarga lo suyo: sin las ciudades ni oficinas de esta.
    let libro = crate::dominio::libro::pruebas::leer(
        e.casos
            .descargar(&administrador(2), ip())
            .await
            .unwrap()
            .contenido,
    );
    assert_eq!(hoja(&libro, "Transportadoras").len(), 1);
    assert_eq!(hoja(&libro, "Oficinas").len(), 1);
}
