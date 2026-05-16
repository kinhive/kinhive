use super::support::TestNode;

pub fn cross_whitelist(a: &TestNode, b: &TestNode) {
    a.state.auth.allow(b.state.endpoint.id());
    b.state.auth.allow(a.state.endpoint.id());
}
