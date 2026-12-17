// SPDX-License-Identifier: Apache-2.0
#include "valkyriesecurity.h"

#include <GlobalStorage.h>
#include <JobQueue.h>
#include <utils/Logger.h>
#include <utils/System.h>

#include <QApplication>
#include <QBoxLayout>
#include <QFontDatabase>
#include <QFrame>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QPalette>
#include <QProcess>
#include <QRegularExpression>
#include <QScrollArea>
#include <QTimer>

CALAMARES_PLUGIN_FACTORY_DEFINITION( SecurityStepFactory, registerPlugin< SecurityStep >(); )

namespace
{
const char HELPER[] = "/usr/bin/valkyrie-boot";
constexpr int LEAST = 8;  // characters in a passphrase

// What was picked. Shared by the three uses of this module, which are separate objects.
struct Picked
{
    QString choice = QStringLiteral( "passphrase" );
    QString passphrase, recoveryKey, oneTime;
    bool encrypted() const { return choice != QLatin1String( "none" ); }
};
Picked picked;

void forget( QString& secret )
{
    secret.fill( QChar( 0 ) );
    secret.clear();
}

// Runs the helper in the live system. Its messages are safe to show; its input never is.
bool helper( const QStringList& args, const QString& input, QString& out )
{
    QProcess process;
    process.start( HELPER, args );
    if ( !process.waitForStarted( 10000 ) )
    {
        out = process.errorString();
        return false;
    }
    process.write( input.toUtf8() );
    process.closeWriteChannel();
    process.waitForFinished( 180000 );
    const bool ok = process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0;
    out = QString::fromUtf8( ok ? process.readAllStandardOutput() : process.readAllStandardError() ).trimmed();
    return ok;
}

// Right after the partition step: every encrypted partition it made gets the recovery key the
// user has just written down. If that fails the installation stops, since the promise is broken.
Calamares::JobResult protect()
{
    bool root = false;
    const auto partitions
        = Calamares::JobQueue::instance()->globalStorage()->value( "partitions" ).toList();
    for ( const auto& entry : partitions )
    {
        const auto partition = entry.toMap();
        const QString passphrase = partition.value( "luksPassphrase" ).toString();
        if ( partition.value( "luksMapperName" ).toString().isEmpty() || passphrase.isEmpty() )
        {
            continue;
        }
        root |= partition.value( "mountPoint" ).toString() == QLatin1String( "/" );
        if ( picked.recoveryKey.isEmpty() )
        {
            return Calamares::JobResult::error(
                QStringLiteral( "This disk has no recovery key" ),
                QStringLiteral( "A partition was encrypted although \"No encryption\" was picked. Start the "
                                "installer again and pick an encrypted option on the Disk security page." ) );
        }
        QString out;
        if ( !helper( { "add-recovery-key", partition.value( "device" ).toString() },
                      passphrase + '\n' + picked.recoveryKey + '\n', out ) )
        {
            return Calamares::JobResult::error(
                QStringLiteral( "The recovery key could not be added to the disk" ), out );
        }
    }
    if ( picked.encrypted() && !root )
    {
        return Calamares::JobResult::error(
            QStringLiteral( "The system partition is not encrypted" ),
            QStringLiteral( "You picked encryption, but the partition for / was made without it. Start the "
                            "installer again. With manual partitioning, keep \"Encrypt\" ticked for it." ) );
    }
    return Calamares::JobResult::ok();
}

// The last step. A failure is not worth losing a finished installation for: the ordinary boot
// files are in place, and the wizard at the first start offers to do this again.
Calamares::JobResult signBoot()
{
    auto* system = Calamares::System::instance();
    auto result = system->targetEnvCommand(
        { HELPER, "install", picked.choice }, QString(), QString(), std::chrono::seconds( 600 ) );
    if ( result.getExitCode() != 0 )
    {
        cWarning() << "Signed boot files were not set up:" << result.getOutput();
    }
    else if ( !picked.oneTime.isEmpty() )
    {
        result = system->targetEnvCommand(
            { HELPER, "request-key" }, QString(), picked.oneTime, std::chrono::seconds( 60 ) );
        if ( result.getExitCode() != 0 )
        {
            cWarning() << "The Secure Boot request was not made:" << result.getOutput();
        }
    }
    forget( picked.passphrase );
    forget( picked.recoveryKey );
    forget( picked.oneTime );
    return Calamares::JobResult::ok();
}

// Runs twice in one installation, see valkyriesecurity.h. The disk always comes first.
class SecurityJob : public Calamares::Job
{
public:
    QString prettyName() const override
    {
        return protectedDisk ? QStringLiteral( "Signing the boot files" ) : QStringLiteral( "Adding the recovery key" );
    }
    int getJobWeight() const override { return 3; }
    Calamares::JobResult exec() override
    {
        if ( protectedDisk )
        {
            return signBoot();
        }
        auto result = protect();
        protectedDisk = bool( result );
        return result;
    }

private:
    static inline bool protectedDisk = false;
};

QLabel* text( const QString& words, const char* style = "" )
{
    auto* label = new QLabel( words );
    label->setWordWrap( true );
    label->setStyleSheet( style );
    return label;
}

QLabel* heading( const QString& words )
{
    return text( words, "font-size: 15pt; font-weight: 600;" );
}

const char QUIET[] = "color: #8b98a9;";
const char WARN[] = "color: #EBCB8B;";
const char GOOD[] = "color: #A3BE8C;";

// A radio button with its explanation under it.
QWidget* option( QRadioButton*& button, const QString& title, const QString& words, QLabel** note = nullptr )
{
    auto* frame = new QFrame;
    auto* box = new QVBoxLayout( frame );
    box->setContentsMargins( 0, 4, 0, 4 );
    box->setSpacing( 3 );
    button = new QRadioButton( title );
    button->setStyleSheet( "font-weight: 600;" );
    button->setAccessibleDescription( words );
    auto* label = text( words );
    label->setIndent( 26 );
    box->addWidget( button );
    box->addWidget( label );
    if ( note )
    {
        *note = text( QString(), WARN );
        ( *note )->setIndent( 26 );
        ( *note )->hide();
        box->addWidget( *note );
    }
    return frame;
}

QLineEdit* field( const QString& name, QBoxLayout* into )
{
    auto* label = new QLabel( name );
    auto* edit = new QLineEdit;
    edit->setMaximumWidth( 460 );
    label->setBuddy( edit );
    into->addWidget( label );
    into->addWidget( edit );
    return edit;
}
}  // namespace

SecurityStep::SecurityStep( QObject* parent )
    : ViewStep( parent )
{
    // Calamares' partition page has an encryption box of its own; see eventFilter().
    qApp->installEventFilter( this );
}

SecurityStep::~SecurityStep()
{
    if ( m_widget && !m_widget->parent() )
    {
        m_widget->deleteLater();
    }
}

Calamares::JobList SecurityStep::jobs() const
{
    return { Calamares::job_ptr( new SecurityJob ) };
}

QString SecurityStep::prettyName() const
{
    return QStringLiteral( "Disk security" );
}

QString SecurityStep::prettyStatus() const
{
    QString words = picked.choice == QLatin1String( "none" )
        ? QStringLiteral( "The disk is <strong>not encrypted</strong>." )
        : picked.choice == QLatin1String( "tpm" )
        ? QStringLiteral( "The disk is <strong>encrypted</strong>. It asks for your passphrase at first,<br/>and unlocks by "
                          "itself once you finish the security setup after the first start." )
        : QStringLiteral( "The disk is <strong>encrypted</strong> and asks for your passphrase at every start." );
    if ( !picked.oneTime.isEmpty() )
    {
        words += QStringLiteral( "<br/>At the first restart, a blue screen asks for your one-time password." );
    }
    return words;
}

QList< SecurityStep::Page > SecurityStep::pages() const
{
    QList< Page > list { Choose };
    if ( !m_none->isChecked() )
    {
        list << Passphrase << Recovery;
    }
    if ( m_canRequest )
    {
        list << OneTime;
    }
    return list;
}

QWidget* SecurityStep::widget()
{
    if ( !m_widget )
    {
        build();
    }
    return m_widget;
}

void SecurityStep::build()
{
    m_widget = new QWidget;
    auto* box = new QVBoxLayout( m_widget );
    box->setContentsMargins( 0, 0, 0, 0 );
    m_stack = new QStackedWidget;
    for ( auto* page : { choosePage(), passphrasePage(), recoveryPage(), oneTimePage() } )
    {
        // Small screens and large fonts: scroll instead of cutting text off.
        auto* scroll = new QScrollArea;
        scroll->setWidgetResizable( true );
        scroll->setFrameShape( QFrame::NoFrame );
        scroll->setWidget( page );
        m_stack->addWidget( scroll );
    }
    box->addWidget( m_stack );
    detect();
    changed();
}

QWidget* SecurityStep::choosePage()
{
    auto* page = new QWidget;
    auto* box = new QVBoxLayout( page );
    box->setSpacing( 6 );
    box->addWidget( heading( "How should your files be protected?" ) );
    box->addWidget( text( "Encryption scrambles everything on the disk, so it can only be read with the right key. "
                          "Turning it on or off later means installing again." ) );
    box->addWidget( option( m_none, "No encryption",
                            "Nothing extra to type. Anyone who gets hold of the computer or its drive can read your files." ) );
    box->addWidget( option( m_phrase, "Encrypt, and type a passphrase (LUKS2) - recommended",
                            "Protects your data if the drive is removed or the machine is stolen. You'll enter a "
                            "passphrase at boot." ) );
    box->addWidget( option( m_tpm, "Encrypt, and unlock automatically (LUKS2 + TPM 2.0)",
                            "Unlocks automatically on this machine. Protects against drive removal, but anyone who can "
                            "power on the machine reaches the login screen. Requires Secure Boot enrollment (guided "
                            "after install).", &m_tpmNote ) );
    m_phrase->setChecked( true );
    for ( auto* button : { m_none, m_phrase, m_tpm } )
    {
        // Each sits in a frame of its own, so Qt does not group them.
        button->setAutoExclusive( false );
        connect( button, &QRadioButton::clicked, this, [ this, button ] {
            for ( auto* other : { m_none, m_phrase, m_tpm } )
            {
                other->setChecked( other == button );
            }
            changed();
        } );
    }
    box->addSpacing( 6 );
    box->addWidget( text( "<b>Which one?</b> The difference is what happens if someone takes the whole computer. With a "
                          "passphrase they get nothing. With automatic unlocking the disk opens for them too, and only "
                          "your sign-in password stands in the way.", QUIET ) );
    box->addWidget( text( "<b>LUKS2</b> is Linux's standard disk encryption. A <b>TPM</b> is a small security chip that "
                          "can keep a key for this one computer. <b>Secure Boot</b> lets the computer start only "
                          "software signed with a key it trusts.", QUIET ) );
    m_found = text( QString(), QUIET );
    box->addWidget( m_found );
    box->addStretch();
    return page;
}

QWidget* SecurityStep::passphrasePage()
{
    auto* page = new QWidget;
    auto* box = new QVBoxLayout( page );
    box->addWidget( heading( "Choose your disk passphrase" ) );
    box->addWidget( text( "You type it when the computer starts, before anything else. It is separate from your sign-in "
                          "password. Four or five unrelated words are strong and easy to remember." ) );
    box->addSpacing( 8 );
    m_first = field( "Passphrase", box );
    m_second = field( "Type it again", box );
    m_reveal = new QCheckBox( "Show what I type" );
    box->addWidget( m_reveal );
    m_phraseNote = text( QString() );
    box->addWidget( m_phraseNote );
    box->addStretch();
    const auto masked = [ this ]( bool show ) {
        m_first->setEchoMode( show ? QLineEdit::Normal : QLineEdit::Password );
        m_second->setEchoMode( show ? QLineEdit::Normal : QLineEdit::Password );
    };
    masked( false );
    connect( m_reveal, &QCheckBox::toggled, this, masked );
    connect( m_first, &QLineEdit::textChanged, this, &SecurityStep::changed );
    connect( m_second, &QLineEdit::textChanged, this, &SecurityStep::changed );
    return page;
}

QWidget* SecurityStep::recoveryPage()
{
    auto* page = new QWidget;
    auto* box = new QVBoxLayout( page );
    box->addWidget( heading( "Save your recovery key" ) );
    box->addWidget( text( "This opens the disk if you forget the passphrase, or if the computer's parts change. Without "
                          "either one, your files are gone: nobody can make this key again, not even us." ) );
    m_key = new QLabel;
    QFont mono = QFontDatabase::systemFont( QFontDatabase::FixedFont );
    mono.setPointSize( 15 );
    m_key->setFont( mono );
    m_key->setAlignment( Qt::AlignCenter );
    m_key->setStyleSheet( "border: 1px solid #4C566A; border-radius: 10px; padding: 14px;" );
    box->addWidget( m_key );
    box->addWidget( text( "Photograph it with your phone or write it down, dashes included, and keep it away from this "
                          "computer. A photo of it can open your disk, so store it like a house key." ) );
    m_saved = new QCheckBox( "I have saved the recovery key somewhere other than this computer" );
    box->addWidget( m_saved );
    m_check = new QWidget;
    auto* check = new QVBoxLayout( m_check );
    check->setContentsMargins( 0, 4, 0, 0 );
    check->addWidget( text( "The key is covered now. Read these two parts from your copy:" ) );
    auto* row = new QHBoxLayout;
    auto* left = new QVBoxLayout;
    auto* right = new QVBoxLayout;
    m_partA = field( "Group 3 (first line)", left );
    m_partB = field( "Group 6 (second line)", right );
    row->addLayout( left );
    row->addLayout( right );
    check->addLayout( row );
    m_savedNote = text( QString() );
    check->addWidget( m_savedNote );
    box->addWidget( m_check );
    box->addStretch();
    connect( m_saved, &QCheckBox::toggled, this, &SecurityStep::changed );
    connect( m_partA, &QLineEdit::textChanged, this, &SecurityStep::changed );
    connect( m_partB, &QLineEdit::textChanged, this, &SecurityStep::changed );
    return page;
}

QWidget* SecurityStep::oneTimePage()
{
    auto* page = new QWidget;
    auto* box = new QVBoxLayout( page );
    box->addWidget( heading( "Get ready for Secure Boot" ) );
    box->addWidget( text( "Secure Boot checks that nobody has swapped the software your computer starts with. For that, "
                          "the computer must learn to trust this system's own key, and it asks you in person." ) );
    box->addWidget( text( "<b>At the first restart you will see a blue screen.</b> You have 10 seconds to press a key. Then:"
                          "<ol><li>Pick <b>Enroll MOK</b></li><li>Pick <b>Continue</b>, then <b>Yes</b></li>"
                          "<li>Type the one-time password from below</li><li>Pick <b>Reboot</b></li></ol>" ) );
    box->addWidget( text( "This confirmation is what makes Secure Boot secure - even we can't skip it for you." ) );
    box->addSpacing( 4 );
    m_once = field( "One-time password (small letters a to z and digits)", box );
    m_onceNote = text( QString() );
    box->addWidget( m_onceNote );
    m_later = new QCheckBox( "Not now. I can do this later from Settings" );
    box->addWidget( m_later );
    box->addWidget( text( "Missed the blue screen? Nothing breaks: the system starts as usual and offers it again.", QUIET ) );
    box->addStretch();
    connect( m_once, &QLineEdit::textChanged, this, &SecurityStep::changed );
    connect( m_later, &QCheckBox::toggled, this, &SecurityStep::changed );
    return page;
}

void SecurityStep::detect()
{
    QString out;
    const bool ok = helper( { "detect" }, QString(), out );
    const auto found = QJsonDocument::fromJson( out.toUtf8() ).object();
    const QString secure = found.value( "secure_boot" ).toString( "unknown" );
    const bool tpm = found.value( "tpm_usable" ).toBool();
    const bool uefi = ok && secure != QLatin1String( "unknown" );
    // In Setup Mode the keys go straight into the firmware later, without the blue screen.
    m_canRequest = uefi && secure != QLatin1String( "setup-mode" );
    if ( !tpm || !uefi )
    {
        m_tpm->setEnabled( false );
        m_tpmNote->setText( !uefi ? "Not available: this computer's firmware has no Secure Boot."
                                  : "Not available: no TPM 2.0 was found. It may be switched off in the firmware settings "
                                    "(also called fTPM, PTT or Security Device)." );
        m_tpmNote->show();
    }
    const QString state = secure == QLatin1String( "on" ) ? "on"
        : secure == QLatin1String( "off" )                ? "off"
        : secure == QLatin1String( "setup-mode" )         ? "waiting for new keys (Setup Mode)"
                                                          : "not available";
    m_found->setText( QString( "Found on this computer: Secure Boot %1, %2, %3." )
                          .arg( state,
                                tpm ? "a TPM 2.0 chip" : "no usable TPM 2.0 chip",
                                found.value( "windows" ).toBool() ? "Windows" : "no Windows" ) );
    if ( picked.recoveryKey.isEmpty() )
    {
        QString key;
        if ( helper( { "new-recovery-key" }, QString(), key ) )
        {
            picked.recoveryKey = key;
        }
    }
}

void SecurityStep::changed()
{
    picked.choice = m_none->isChecked() ? "none" : m_tpm->isChecked() ? "tpm" : "passphrase";

    const QString first = m_first->text(), second = m_second->text();
    if ( first.isEmpty() )
    {
        m_phraseNote->clear();
    }
    else if ( first.size() < LEAST )
    {
        m_phraseNote->setStyleSheet( WARN );
        m_phraseNote->setText( QString( "Use at least %1 characters." ).arg( LEAST ) );
    }
    else if ( first != second )
    {
        m_phraseNote->setStyleSheet( WARN );
        m_phraseNote->setText( second.isEmpty() ? QString() : "The two are not the same yet." );
    }
    else
    {
        const bool plain = std::all_of( first.begin(), first.end(), []( QChar c ) { return c >= ' ' && c <= '~'; } );
        m_phraseNote->setStyleSheet( plain ? GOOD : WARN );
        m_phraseNote->setText( plain ? "They match."
                                     : "They match, but the start screen may not be able to type special letters such as "
                                       "é or ß. Plain letters, digits and spaces are safer." );
    }
    picked.passphrase = picked.encrypted() ? first : QString();

    const auto groups = picked.recoveryKey.split( '-' );
    const bool covered = m_saved->isChecked();
    if ( groups.size() == 8 )
    {
        const QString shown = groups.mid( 0, 4 ).join( '-' ) + "-\n" + groups.mid( 4 ).join( '-' );
        QString hidden = shown;
        m_key->setText( covered ? hidden.replace( QRegularExpression( "[a-z]" ), QStringLiteral( "•" ) ) : shown );
    }
    else
    {
        m_key->setText( "The recovery key could not be made. Close the installer and start it again." );
    }
    m_check->setVisible( covered );
    const bool full = m_partA->text().trimmed().size() >= 8 && m_partB->text().trimmed().size() >= 8;
    const bool right = groups.size() == 8 && m_partA->text().trimmed().toLower() == groups[ 2 ]
        && m_partB->text().trimmed().toLower() == groups[ 5 ];
    m_savedNote->setStyleSheet( right ? GOOD : WARN );
    m_savedNote->setText( right ? "That is right. You can go on."
                              : full ? "That is not what the key says. Untick the box to see it again." : QString() );

    const QString once = m_once->text();
    static const QRegularExpression allowed( "^[a-z0-9]{8,64}$" );
    const bool fine = allowed.match( once ).hasMatch();
    m_once->setEnabled( !m_later->isChecked() );
    m_onceNote->setStyleSheet( fine ? GOOD : WARN );
    m_onceNote->setText( m_later->isChecked() || once.isEmpty() ? QString()
                             : fine ? "Good. Write it down until the restart; after that you can forget it."
                                    : "Use 8 to 64 small letters and digits. The blue screen may not know your keyboard layout." );
    picked.oneTime = m_canRequest && !m_later->isChecked() && fine ? once : QString();

    emit nextStatusChanged( isNextEnabled() );
}

bool SecurityStep::isNextEnabled() const
{
    if ( !m_stack )
    {
        return false;
    }
    switch ( m_stack->currentIndex() )
    {
    case Passphrase:
        return m_first->text().size() >= LEAST && m_first->text() == m_second->text();
    case Recovery:
    {
        const auto groups = picked.recoveryKey.split( '-' );
        return m_saved->isChecked() && groups.size() == 8 && m_partA->text().trimmed().toLower() == groups[ 2 ]
            && m_partB->text().trimmed().toLower() == groups[ 5 ];
    }
    case OneTime:
        return m_later->isChecked() || !picked.oneTime.isEmpty();
    default:
        return true;
    }
}

bool SecurityStep::isAtBeginning() const
{
    return !m_stack || m_stack->currentIndex() == Choose;
}

bool SecurityStep::isAtEnd() const
{
    return !m_stack || m_stack->currentIndex() == pages().last();
}

void SecurityStep::show( Page page )
{
    m_stack->setCurrentIndex( page );
    if ( page == Passphrase )
    {
        m_first->setFocus();
    }
    else if ( page == OneTime )
    {
        m_once->setFocus();
    }
    changed();
}

void SecurityStep::next()
{
    const auto list = pages();
    const int at = list.indexOf( Page( m_stack->currentIndex() ) );
    if ( at >= 0 && at + 1 < list.size() )
    {
        show( list[ at + 1 ] );
    }
}

void SecurityStep::back()
{
    const auto list = pages();
    const int at = list.indexOf( Page( m_stack->currentIndex() ) );
    show( at > 0 ? list[ at - 1 ] : Choose );
}

void SecurityStep::onActivate()
{
    changed();
}

void SecurityStep::onLeave()
{
    m_reveal->setChecked( false );
}

// Calamares' partition page and its "create partition" dialog each hold an EncryptWidget: a tick
// box and two passphrase fields. The choice was made on our page, so it is filled in from there
// whenever it appears. On the page itself it is then locked; in the dialog it stays free, as with
// manual partitioning some partitions should not be encrypted. protect() checks the result.
bool SecurityStep::eventFilter( QObject* object, QEvent* event )
{
    if ( event->type() == QEvent::Show && object->isWidgetType()
         && !qstrcmp( object->metaObject()->className(), "PartitionLabelsView" ) )
    {
        // It writes the partitions' names in black whatever the theme: give it a light ground.
        auto* labels = static_cast< QWidget* >( object );
        QPalette light( QColor( "#C9D1DC" ) );
        labels->setPalette( light );
    }
    if ( event->type() == QEvent::Show && object->isWidgetType()
         && !qstrcmp( object->metaObject()->className(), "EncryptWidget" ) )
    {
        QPointer< QWidget > box = static_cast< QWidget* >( object );
        // After the page has finished its own setting up.
        QTimer::singleShot( 0, this, [ box ] {
            if ( !box )
            {
                return;
            }
            auto* tick = box->findChild< QCheckBox* >( "m_encryptCheckBox" );
            auto* first = box->findChild< QLineEdit* >( "m_passphraseLineEdit" );
            auto* second = box->findChild< QLineEdit* >( "m_confirmLineEdit" );
            if ( !tick || !first || !second )
            {
                cWarning() << "The partition page's encryption box has changed; it must be filled in by hand.";
                return;
            }
            box->setEnabled( true );
            tick->setChecked( picked.encrypted() );
            if ( picked.encrypted() )
            {
                for ( auto* edit : { first, second } )
                {
                    if ( edit->text() == picked.passphrase )
                    {
                        continue;
                    }
                    // Typed in, not set: the widget listens to typing only.
                    edit->selectAll();
                    QKeyEvent typed( QEvent::KeyPress, 0, Qt::NoModifier, picked.passphrase );
                    QApplication::sendEvent( edit, &typed );
                }
            }
            const bool dialog = box->window()->inherits( "QDialog" );
            box->setEnabled( dialog && picked.encrypted() );
            box->setToolTip( "Set on the Disk security page" );
        } );
    }
    return ViewStep::eventFilter( object, event );
}
