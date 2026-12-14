import ProjectController from './ProjectController'
import IssueController from './IssueController'
import EventController from './EventController'
import ReleaseController from './ReleaseController'

const V1 = {
    ProjectController: Object.assign(ProjectController, ProjectController),
    IssueController: Object.assign(IssueController, IssueController),
    EventController: Object.assign(EventController, EventController),
    ReleaseController: Object.assign(ReleaseController, ReleaseController),
}

export default V1