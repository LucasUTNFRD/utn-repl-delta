<?php
// Configuration for the disposable Docker test only.
unset($CFG);
global $CFG;
$CFG = new stdClass();
$CFG->dbtype = 'pgsql';
$CFG->dblibrary = 'native';
$CFG->dbhost = '127.0.0.1';
$CFG->dbname = 'moodle';
$CFG->dbuser = 'moodle';
$CFG->dbpass = getenv('MOODLE_DB_PASSWORD');
$CFG->prefix = 'mdl_';
$CFG->dboptions = ['dbport' => getenv('DATABASE_PORT')];
$CFG->wwwroot = getenv('MOODLE_ORIGIN');
$CFG->dataroot = '/var/moodledata';
$CFG->directorypermissions = 02770;
$CFG->admin = 'admin';
$CFG->sslproxy = true;
$CFG->curlsecurityblockedhosts = str_replace(',', "\n", getenv('MOODLE_BLOCKED_HOSTS'));
$CFG->curlsecurityallowedport = parse_url(getenv('TOOL_ORIGIN'), PHP_URL_PORT);
$CFG->noreplyaddress = 'noreply@example.invalid';
$CFG->noemailever = true;
require_once(__DIR__ . '/lib/setup.php');
