// SPDX-License-Identifier: Apache-2.0
//
// The installer's disk security step. It stands in front of Calamares' own partition page and is
// listed three times in settings.conf, always as the same instance (Calamares gives every further
// instance of a page its own place in the sidebar):
//
//   show              the pages: what to encrypt with, passphrase, recovery key, one-time
//                     password for the Secure Boot screen
//   exec, 1st time    right after the disk was made: add the recovery key
//   exec, 2nd time    last: signed boot files and the Secure Boot request
//
// Everything that touches a disk or the firmware is done by `valkyrie-boot` (valkyrie-core). The
// passphrase, recovery key and one-time password stay in this process's memory and go to it
// through pipes: never to a file, a command line, the log or Calamares' global storage.
#pragma once

#include <Job.h>
#include <utils/PluginFactory.h>
#include <viewpages/ViewStep.h>

#include <QCheckBox>
#include <QLabel>
#include <QLineEdit>
#include <QPointer>
#include <QRadioButton>
#include <QStackedWidget>

class SecurityStep : public Calamares::ViewStep
{
    Q_OBJECT
public:
    explicit SecurityStep( QObject* parent = nullptr );
    ~SecurityStep() override;

    QString prettyName() const override;
    QString prettyStatus() const override;
    QWidget* widget() override;
    void next() override;
    void back() override;
    bool isNextEnabled() const override;
    bool isBackEnabled() const override { return true; }
    bool isAtBeginning() const override;
    bool isAtEnd() const override;
    void onActivate() override;
    void onLeave() override;
    Calamares::JobList jobs() const override;

    bool eventFilter( QObject* object, QEvent* event ) override;

private:
    enum Page { Choose, Passphrase, Recovery, OneTime };
    QList< Page > pages() const;
    void show( Page page );
    void changed();
    void build();
    void detect();
    QWidget* choosePage();
    QWidget* passphrasePage();
    QWidget* recoveryPage();
    QWidget* oneTimePage();

    QPointer< QWidget > m_widget;
    QStackedWidget* m_stack = nullptr;
    QRadioButton *m_none = nullptr, *m_phrase = nullptr, *m_tpm = nullptr;
    QLabel *m_found = nullptr, *m_phraseNote = nullptr, *m_savedNote = nullptr, *m_onceNote = nullptr;
    QLabel *m_key = nullptr, *m_tpmNote = nullptr;
    QLineEdit *m_first = nullptr, *m_second = nullptr, *m_partA = nullptr, *m_partB = nullptr, *m_once = nullptr;
    QCheckBox *m_saved = nullptr, *m_later = nullptr, *m_reveal = nullptr;
    QWidget* m_check = nullptr;
    bool m_canRequest = false;
};

CALAMARES_PLUGIN_FACTORY_DECLARATION( SecurityStepFactory )
