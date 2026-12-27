// Included by shell/explore/login.rs. Session.message holds the profile label after finish().
impl Explore {
    pub(in crate::shell) fn account_status(&self) -> crate::shell::accounts::Status<'_> {
        let session = &self.login;
        crate::shell::accounts::Status {
            epoch: session.epoch,
            name: session.jar.as_ref().map(|_| session.message.as_str()),
            busy: session.busy,
            message: if session.jar.is_none() {
                &session.message
            } else {
                ""
            },
            image: session.image.clone(),
        }
    }
}
