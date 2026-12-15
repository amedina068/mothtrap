import MemberController from './MemberController'
import NotificationChannelController from './NotificationChannelController'

const Organization = {
    MemberController: Object.assign(MemberController, MemberController),
    NotificationChannelController: Object.assign(NotificationChannelController, NotificationChannelController),
}

export default Organization