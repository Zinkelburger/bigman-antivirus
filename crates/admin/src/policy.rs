//! The polkit policy: one action per operation, chosen by pkexec from the
//! program's real path (`org.freedesktop.policykit.exec.path`) and its first
//! argument (`org.freedesktop.policykit.exec.argv1`). Every action asks for an
//! administrator's password every time (`auth_admin`, not `auth_admin_keep`):
//! polkit keeps a `_keep` authorization for the process that asked, and that
//! process is bigmand, which any program running as the user can ask to repeat
//! a change, so a kept authorization would let one approval cover changes the
//! approver never saw. The checked-in file under packaging/linux is this
//! output; a test keeps them equal.
use crate::{ops, PACKAGED_PATH};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The policy file's text.
pub fn xml() -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE policyconfig PUBLIC \"-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN\"\n \
         \"http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd\">\n\
         <!-- Bigman's administrator entry point: one action per operation of\n     \
         /usr/libexec/bigman/bigman-admin, which prints this file itself. The\n     \
         action IDs are stable; docs/organizations.md lists them. -->\n\
         <policyconfig>\n  \
         <vendor>Bigman</vendor>\n  \
         <vendor_url>https://github.com/Zinkelburger/bigman-antivirus</vendor_url>\n",
    );
    for a in ops::actions() {
        out.push_str(&format!(
            "\n  <action id=\"{id}\">\n    \
             <description>{description}</description>\n    \
             <message>{message}</message>\n    \
             <defaults>\n      \
             <allow_any>auth_admin</allow_any>\n      \
             <allow_inactive>auth_admin</allow_inactive>\n      \
             <allow_active>auth_admin</allow_active>\n    \
             </defaults>\n    \
             <annotate key=\"org.freedesktop.policykit.exec.path\">{PACKAGED_PATH}</annotate>\n    \
             <annotate key=\"org.freedesktop.policykit.exec.argv1\">{name}</annotate>\n  \
             </action>\n",
            id = a.id(),
            description = escape(&a.description),
            message = escape(&a.message),
            name = a.name,
        ));
    }
    out.push_str("</policyconfig>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &str = include_str!("../../../packaging/linux/org.bigman.admin.policy");

    #[test]
    fn the_shipped_policy_is_the_generated_one() {
        assert_eq!(
            SHIPPED,
            xml(),
            "regenerate with: cargo run -p bigman-admin -- --policy > packaging/linux/org.bigman.admin.policy"
        );
    }

    #[test]
    fn every_action_names_this_program_and_one_first_argument() {
        let text = xml();
        for a in ops::actions() {
            let block = text
                .split("<action id=")
                .find(|b| b.starts_with(&format!("\"{}\"", a.id())))
                .unwrap();
            assert!(block.contains(&format!(
                "<annotate key=\"org.freedesktop.policykit.exec.argv1\">{}</annotate>",
                a.name
            )));
            assert!(block.contains(&format!(
                "<annotate key=\"org.freedesktop.policykit.exec.path\">{PACKAGED_PATH}</annotate>"
            )));
            // pkexec takes the first action with a matching path and either a
            // matching argv1 or none at all, so an action without argv1 would
            // take every operation.
            assert_eq!(block.matches("exec.argv1").count(), 1);
            assert!(!block.contains("_keep"));
        }
        assert_eq!(text.matches("<action id=").count(), ops::actions().len());
    }
}
