import ProjectController from './ProjectController'
import FirstEventController from './FirstEventController'
import IssueController from './IssueController'
import IssueStateController from './IssueStateController'
import ReleaseController from './ReleaseController'
import AlertRuleController from './AlertRuleController'
import ProjectKeyController from './ProjectKeyController'
import ProjectSettingsController from './ProjectSettingsController'

const Projects = {
    ProjectController: Object.assign(ProjectController, ProjectController),
    FirstEventController: Object.assign(FirstEventController, FirstEventController),
    IssueController: Object.assign(IssueController, IssueController),
    IssueStateController: Object.assign(IssueStateController, IssueStateController),
    ReleaseController: Object.assign(ReleaseController, ReleaseController),
    AlertRuleController: Object.assign(AlertRuleController, AlertRuleController),
    ProjectKeyController: Object.assign(ProjectKeyController, ProjectKeyController),
    ProjectSettingsController: Object.assign(ProjectSettingsController, ProjectSettingsController),
}

export default Projects