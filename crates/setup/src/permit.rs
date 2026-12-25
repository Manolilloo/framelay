//! El permiso para medir fotogramas: pertenecer a «Usuarios del registro de rendimiento».

use crate::{
    sid::{Sid, my_sid},
    wide,
};
use windows_sys::Win32::{
    Foundation::ERROR_MEMBER_IN_ALIAS,
    NetworkManagement::NetManagement::{
        LOCALGROUP_MEMBERS_INFO_0, LOCALGROUP_USERS_INFO_0, MAX_PREFERRED_LENGTH, NetApiBufferFree,
        NetLocalGroupAddMembers, NetUserGetLocalGroups,
    },
    Security::CheckTokenMembership,
};

const GROUP: &str = "S-1-5-32-559";
const ADMINISTRATORS: &str = "S-1-5-32-544";

/// ¿Puede medir fotogramas quien ha abierto el programa?
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fps {
    Ok,
    Missing,
    /// Ya tiene el permiso, pero Windows no lo aplica hasta que vuelva a iniciar sesión.
    Relogin,
}

pub fn fps() -> Fps {
    let has = |g: &str| {
        let mut yes = 0;
        // SAFETY: grupo válido mientras dura la llamada; sin token se mira el de este programa.
        Sid::parse(g)
            .is_none_or(|s| unsafe { CheckTokenMembership(std::ptr::null_mut(), s.0, &mut yes) == 0 || yes != 0 })
    };
    match () {
        // Si no se puede saber, no se molesta con un aviso que podría ser falso.
        () if has(GROUP) || has(ADMINISTRATORS) => Fps::Ok,
        () if after_login() => Fps::Relogin,
        () => Fps::Missing,
    }
}

/// ¿Está ya el usuario en el grupo, aunque su sesión sea anterior y aún no lo note?
fn after_login() -> bool {
    let member = || {
        let (_, group) = Sid::parse(GROUP)?.account()?;
        let (domain, name) = Sid::parse(&my_sid()?)?.account()?;
        let user = wide(&format!("{domain}\\{name}"));
        let (mut list, mut n, mut total) = (std::ptr::null_mut::<u8>(), 0, 0);
        // SAFETY: Windows reserva la lista, con `n` elementos; se copian antes de liberarla.
        unsafe {
            let r = NetUserGetLocalGroups(
                std::ptr::null(),
                user.as_ptr(),
                0,
                0,
                &mut list,
                MAX_PREFERRED_LENGTH,
                &mut n,
                &mut total,
            );
            if r != 0 || list.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(list.cast::<LOCALGROUP_USERS_INFO_0>(), n as usize);
            let want = wide(&group);
            let same = |p: *const u16| want.iter().enumerate().all(|(i, c)| *p.add(i) == *c);
            let yes = all.iter().any(|g| !g.lgrui0_name.is_null() && same(g.lgrui0_name));
            NetApiBufferFree(list.cast());
            Some(yes)
        }
    };
    member().unwrap_or(false)
}

/// Añade a ese usuario, y solo a ese grupo. Necesita permisos de administrador.
pub fn grant_fps(user: &str) -> Result<(), String> {
    let who = Sid::parse(user).filter(|_| user.starts_with("S-1-")).ok_or("usuario no válido")?;
    let (_, group) = Sid::parse(GROUP).and_then(|g| g.account()).ok_or("este Windows no tiene el grupo necesario")?;
    let one = LOCALGROUP_MEMBERS_INFO_0 { lgrmi0_sid: who.0 };
    // SAFETY: un elemento, vivo durante la llamada.
    let r = unsafe {
        NetLocalGroupAddMembers(std::ptr::null(), wide(&group).as_ptr(), 0, (&raw const one).cast::<u8>(), 1)
    };
    match r {
        0 | ERROR_MEMBER_IN_ALIAS => Ok(()),
        e => Err(std::io::Error::from_raw_os_error(e as i32).to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_cannot_be_granted_without_permission_or_to_anything() {
        assert!(grant_fps("Administrador").unwrap_err().contains("no válido"));
        assert!(grant_fps("BA").is_err(), "ni con las abreviaturas de Windows");
        // Quien ya lo nota en su sesión también está en la lista del grupo: comprueba que se lee bien.
        let mut yes = 0;
        let g = Sid::parse(GROUP).unwrap();
        // SAFETY: grupo válido mientras dura la llamada.
        unsafe { CheckTokenMembership(std::ptr::null_mut(), g.0, &mut yes) };
        assert!(yes == 0 || (after_login() && fps() == Fps::Ok));
    }
}
