import AgentDocsController from './AgentDocsController'
import Api from './Api'
import SetupController from './SetupController'
import LoginLinkController from './LoginLinkController'
import InvitationController from './InvitationController'
import Projects from './Projects'
import Organization from './Organization'
import Settings from './Settings'

const Controllers = {
    AgentDocsController: Object.assign(AgentDocsController, AgentDocsController),
    Api: Object.assign(Api, Api),
    SetupController: Object.assign(SetupController, SetupController),
    LoginLinkController: Object.assign(LoginLinkController, LoginLinkController),
    InvitationController: Object.assign(InvitationController, InvitationController),
    Projects: Object.assign(Projects, Projects),
    Organization: Object.assign(Organization, Organization),
    Settings: Object.assign(Settings, Settings),
}

export default Controllers