import projects from './projects'
import issues from './issues'

const v1 = {
    projects: Object.assign(projects, projects),
    issues: Object.assign(issues, issues),
}

export default v1