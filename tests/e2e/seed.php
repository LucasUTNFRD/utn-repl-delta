<?php
// Provision test data through Moodle's core APIs in the disposable installation.
define('CLI_SCRIPT', true);

require('/var/www/html/config.php');
require_once($CFG->dirroot . '/course/lib.php');
require_once($CFG->dirroot . '/course/modlib.php');
require_once($CFG->dirroot . '/mod/lti/locallib.php');
require_once($CFG->dirroot . '/user/lib.php');

$USER = get_admin();
\core\session\manager::set_user($USER);
$origin = getenv('TOOL_ORIGIN');
$launch = $origin . '/lti/launch';
$activityname = 'REPL-Delta synthetic exercise';

$course = create_course((object) [
    'fullname' => 'REPL-Delta integration course',
    'shortname' => 'REPLD-E2E',
    'category' => 1,
    'format' => 'topics',
]);
$instance = $DB->get_record('enrol', ['courseid' => $course->id, 'enrol' => 'manual'], '*', MUST_EXIST);
$manual = enrol_get_plugin('manual');
$actors = [
    'instructor' => ['Inez', 'Instructor', 'editingteacher'],
    'reader' => ['Rae', 'Reader', 'student'],
    'writer' => ['Will', 'Writer', 'student'],
];
$ids = [];
foreach ($actors as $username => [$firstname, $lastname, $roleshortname]) {
    $ids[$username] = user_create_user((object) [
        'username' => $username,
        'firstname' => $firstname,
        'lastname' => $lastname,
        'email' => "$username@example.invalid",
        'auth' => 'manual',
        'confirmed' => 1,
        'mnethostid' => $CFG->mnet_localhost_id,
        'password' => getenv('MOODLE_FIXTURE_PASSWORD'),
    ]);
    $roleid = $DB->get_field('role', 'id', ['shortname' => $roleshortname], MUST_EXIST);
    $manual->enrol_user($instance, $ids[$username], $roleid);
}

$typeid = lti_add_type((object) ['state' => LTI_TOOL_STATE_CONFIGURED], (object) [
    'lti_typename' => 'REPL-Delta integration tool',
    'lti_toolurl' => $launch,
    'lti_ltiversion' => LTI_VERSION_1P3,
    'lti_initiatelogin' => $origin . '/lti/login',
    'lti_redirectionuris' => $launch,
    'lti_keytype' => LTI_JWK_KEYSET,
    'lti_publickeyset' => $origin . '/jwks.json',
    'lti_launchcontainer' => LTI_LAUNCH_CONTAINER_REPLACE_MOODLE_WINDOW,
    'lti_acceptgrades' => LTI_SETTING_ALWAYS,
    'lti_sendname' => LTI_SETTING_NEVER,
    'lti_sendemailaddr' => LTI_SETTING_NEVER,
    'ltiservice_gradesynchronization' => 1,
]);
$tool = $DB->get_record('lti_types', ['id' => $typeid], '*', MUST_EXIST);
$moduleid = $DB->get_field('modules', 'id', ['name' => 'lti'], MUST_EXIST);
$activity = add_moduleinfo((object) [
    'course' => $course->id,
    'module' => $moduleid,
    'modulename' => 'lti',
    'section' => 1,
    'visible' => 1,
    'name' => $activityname,
    'intro' => '',
    'introformat' => FORMAT_HTML,
    'typeid' => $typeid,
    'toolurl' => $launch,
    'launchcontainer' => LTI_LAUNCH_CONTAINER_REPLACE_MOODLE_WINDOW,
    'instructorchoiceacceptgrades' => LTI_SETTING_ALWAYS,
    'instructorchoicesendname' => LTI_SETTING_NEVER,
    'instructorchoicesendemailaddr' => LTI_SETTING_NEVER,
    'grade' => 100,
], $course);
echo json_encode([
    'course' => $course->id,
    'activity' => $activityname,
    'resource_link' => (string) $activity->instance,
    'client_id' => $tool->clientid,
    'deployment_id' => (string) $typeid,
    'users' => $ids,
], JSON_THROW_ON_ERROR), PHP_EOL;
